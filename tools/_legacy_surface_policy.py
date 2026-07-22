"""Monotonic retirement ledger for the pre-vNext Fret public surface."""

from __future__ import annotations

import hashlib
import inspect
import json
import os
import re
import subprocess
import sys
import tempfile
from bisect import bisect_right
from collections import Counter
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Iterable, Mapping, Sequence

import tomllib


LEDGER_RELATIVE_PATH = Path("tools/vnext/legacy_surface_allowance.toml")
SCHEMA_VERSION = 2
SCANNER_CONTRACT_VERSION = 2
TEXT_SUFFIXES = frozenset(
    {".json", ".md", ".ps1", ".py", ".rs", ".sh", ".toml", ".txt", ".yaml", ".yml"}
)
ALWAYS_HISTORICAL_DOC_DIRS = frozenset({"archive"})
HISTORICAL_WORKSTREAM_STATUSES = frozenset({"closed", "historical"})
EXPLICIT_HISTORICAL_DOC_PATTERNS = (
    r"(?im)^\s*Status\s*:\s*Superseded\b",
    r'(?im)^\s*"status"\s*:\s*"superseded"\s*,?\s*$',
    r"(?im)^\s*artifact_role\s*:\s*historical\s*$",
    r"(?im)^\s*status\s*:\s*superseded\s*$",
    r"(?im)^\s*superseded_by\s*:\s*\S+\s*$",
)
EXCLUDED_TOOL_DIRS = frozenset({"fixtures", "vnext", "vnext_topology", "__pycache__"})
EXCLUDED_TREE_DIRS = frozenset({"__pycache__", "target"})
EXCLUDED_TOOL_FILES = frozenset(
    {
        "_legacy_surface_policy.py",
        "check_layering.py",
        "check_surface_policy.py",
        "check_vnext_topology.py",
        "generate_legacy_surface_baseline.py",
        "test_check_layering.py",
        "test_check_surface_policy.py",
        "test_check_vnext_topology.py",
    }
)
SCANNER_IMPLEMENTATION_FUNCTIONS = (
    "required_roots_from_disposition",
    "callsite_fingerprint",
    "_historical_workstream_slugs",
    "_is_explicitly_historical_doc",
    "_is_scannable_path_location",
    "_is_scannable_file",
    "_iter_tree_files",
    "_iter_root_files",
    "scan_observations",
    "resolve_commit",
    "_tree_blobs_at_commit",
    "_path_belongs_to_scan_root",
    "scan_observations_at_commit",
    "_belongs_to_root",
)


@dataclass(frozen=True)
class LegacyRule:
    rule: str
    pattern: str

    @property
    def regex(self) -> re.Pattern[str]:
        return re.compile(self.pattern.replace(r"\s", r"[^\S\r\n]"))


@dataclass(frozen=True)
class Observation:
    root: str
    path: Path
    rule: str
    count: int
    fingerprints: tuple[str, ...]
    line_no: int
    source: str


@dataclass(frozen=True)
class AllowanceRecord:
    baseline: int
    allowance: int
    baseline_fingerprints: tuple[str, ...]
    allowance_fingerprints: tuple[str, ...]


@dataclass(frozen=True)
class TransitionAllowanceBudgets:
    compare: Counter[tuple[str, str]]
    current: Counter[tuple[str, str]]


@dataclass(frozen=True)
class LedgerViolation:
    rule: str
    message: str
    path: Path
    line_no: int = 1
    source: str = ""


def crate_name_pattern(name: str) -> str:
    variants = {re.escape(name), re.escape(name.replace("-", "_"))}
    return rf"(?<![A-Za-z0-9_-])(?:{'|'.join(sorted(variants))})(?![A-Za-z0-9_-])"


RULES: tuple[LegacyRule, ...] = (
    LegacyRule("authoring.app-ui", r"\bAppUi\s*<"),
    LegacyRule("authoring.ui-child", r"\bUiChild\b"),
    LegacyRule("authoring.into-ui-element", r"\bIntoUiElement(?:InExt)?\b"),
    LegacyRule("authoring.ui-builder", r"\bUiBuilder\b"),
    LegacyRule("authoring.ui-patch-target", r"\bUiPatchTarget\b"),
    LegacyRule(
        "authoring.render-trait",
        r"\b(?:pub\s+)?trait\s+Render\b|\bimpl(?:\s*<[^\n>]*>)?\s+Render(?:\s*<[^\n>]*>)?\s+for\b",
    ),
    LegacyRule("state.model", r"\bModel\s*<"),
    LegacyRule("state.weak-model", r"\bWeakModel\b"),
    LegacyRule("state.model-store", r"\bModelStore\b"),
    LegacyRule("state.local-state", r"\bLocalState\b"),
    LegacyRule(
        "state.global-type",
        r"\b(?:Global|GlobalMut)\s*<|\b(?:pub\s+)?trait\s+Global\b|\bimpl(?:\s*<[^\n>]*>)?\s+Global\s+for\b",
    ),
    LegacyRule(
        "state.global-api",
        r"\.\s*(?:set_global|remove_global|try_global|global_mut|global)\s*(?:<|\()",
    ),
    LegacyRule("extension.plugin-registrar", r"\bPluginRegistrar\b"),
    LegacyRule(
        "extension.plugin-trait",
        r"\b(?:pub\s+)?trait\s+Plugin\b|\bimpl(?:\s*<[^\n>]*>)?\s+Plugin(?:\s*<[^\n>]*>)?\s+for\b",
    ),
    LegacyRule("extension.install-into-app", r"\bInstallIntoApp\b"),
    LegacyRule("host.ui-host", r"\bUiHost\b"),
    LegacyRule("host.fn-driver", r"\bFnDriver\b"),
    LegacyRule("host.ui-app-driver", r"\bUiAppDriver\b"),
    LegacyRule("host.winit-app-driver", r"\bWinitAppDriver\b"),
    LegacyRule("host.fret-app", r"\bFretApp\b"),
    LegacyRule("host.ui-tree-generic", r"\bUiTree\s*<"),
    LegacyRule("host.element-context-generic", r"\bElementContext\s*<"),
    LegacyRule("host.widget-generic", r"\bWidget\s*<"),
    *tuple(
        LegacyRule(f"compat.{name}", crate_name_pattern(name))
        for name in (
            "fret-app",
            "fret-ui-app",
            "fret-framework",
            "fret-launch",
            "fret-render-core",
            "fret-platform-native",
            "fret-platform-web",
            "fret-runner-winit",
            "fret-runner-web",
            "fret-bootstrap",
            "fret-ui-kit",
        )
    ),
)
RULE_BY_NAME = {rule.rule: rule for rule in RULES}
RULE_HINTS: dict[str, tuple[str, ...]] = {
    "authoring.app-ui": ("AppUi",),
    "authoring.ui-child": ("UiChild",),
    "authoring.into-ui-element": ("IntoUiElement",),
    "authoring.ui-builder": ("UiBuilder",),
    "authoring.ui-patch-target": ("UiPatchTarget",),
    "authoring.render-trait": ("Render",),
    "state.model": ("Model",),
    "state.weak-model": ("WeakModel",),
    "state.model-store": ("ModelStore",),
    "state.local-state": ("LocalState",),
    "state.global-type": ("Global",),
    "state.global-api": (
        "set_global",
        "remove_global",
        "try_global",
        "global_mut",
        "global",
    ),
    "extension.plugin-registrar": ("PluginRegistrar",),
    "extension.plugin-trait": ("Plugin",),
    "extension.install-into-app": ("InstallIntoApp",),
    "host.ui-host": ("UiHost",),
    "host.fn-driver": ("FnDriver",),
    "host.ui-app-driver": ("UiAppDriver",),
    "host.winit-app-driver": ("WinitAppDriver",),
    "host.fret-app": ("FretApp",),
    "host.ui-tree-generic": ("UiTree",),
    "host.element-context-generic": ("ElementContext",),
    "host.widget-generic": ("Widget",),
    **{
        f"compat.{name}": (name, name.replace("-", "_"))
        for name in (
            "fret-app",
            "fret-ui-app",
            "fret-framework",
            "fret-launch",
            "fret-render-core",
            "fret-platform-native",
            "fret-platform-web",
            "fret-runner-winit",
            "fret-runner-web",
            "fret-bootstrap",
            "fret-ui-kit",
        )
    },
}
if set(RULE_HINTS) != set(RULE_BY_NAME):
    raise RuntimeError("every legacy-surface rule must declare exact prefilter hints")


def scanner_contract_digest() -> str:
    contract = {
        "version": SCANNER_CONTRACT_VERSION,
        "rules": [(rule.rule, rule.pattern) for rule in RULES],
        "rule_hints": {name: list(hints) for name, hints in sorted(RULE_HINTS.items())},
        "text_suffixes": sorted(TEXT_SUFFIXES),
        "always_historical_doc_dirs": sorted(ALWAYS_HISTORICAL_DOC_DIRS),
        "historical_workstream_statuses": sorted(HISTORICAL_WORKSTREAM_STATUSES),
        "explicit_historical_doc_patterns": list(EXPLICIT_HISTORICAL_DOC_PATTERNS),
        "excluded_tree_dirs": sorted(EXCLUDED_TREE_DIRS),
        "excluded_tool_dirs": sorted(EXCLUDED_TOOL_DIRS),
        "excluded_tool_files": sorted(EXCLUDED_TOOL_FILES),
        "tool_file_prefix_exclusion": "test_",
        "root_registry": "package-disposition-paths-plus-dot-github-docs-tools",
        "root_ownership": "sorted-roots-first-file-owner-with-root-dot-limited-to-top-level-files",
        "matching": "whole-text-line-bounded-regex-count-with-callsite-fingerprint-v1",
        "callsite_fingerprint": "sha256(rule-nul-normalized-line-nul-normalized-match)",
        "decode": "utf-8-errors-replace-splitlines",
        "legacy_rule": inspect.getsource(LegacyRule),
        "implementation": {
            name: inspect.getsource(globals()[name])
            for name in SCANNER_IMPLEMENTATION_FUNCTIONS
        },
    }
    payload = json.dumps(contract, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(payload).hexdigest()


def pattern_registry_digest() -> str:
    """Compatibility name for callers written before the scanner-contract ledger."""

    return scanner_contract_digest()


def callsite_fingerprint(rule: str, source_line: str, matched_text: str) -> str:
    normalized_line = " ".join(source_line.split())
    normalized_match = " ".join(matched_text.split())
    payload = f"{rule}\0{normalized_line}\0{normalized_match}".encode("utf-8")
    return hashlib.sha256(payload).hexdigest()


def required_roots_from_disposition(repo_root: Path) -> set[str]:
    disposition_path = repo_root / "tools/vnext/package_disposition.toml"
    data = tomllib.loads(disposition_path.read_text(encoding="utf-8"))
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
        raise ValueError(f"package disposition contains invalid scan roots: {invalid}")
    return roots


def _historical_workstream_slugs(repo_root: Path) -> frozenset[str]:
    slugs: set[str] = set()
    workstreams = repo_root / "docs/workstreams"
    if not workstreams.is_dir():
        return frozenset()
    for manifest in workstreams.glob("*/WORKSTREAM.json"):
        try:
            data = json.loads(manifest.read_text(encoding="utf-8"))
        except (OSError, UnicodeError, json.JSONDecodeError):
            continue
        status = data.get("status")
        if isinstance(status, str) and status.lower() in HISTORICAL_WORKSTREAM_STATUSES:
            slugs.add(manifest.parent.name)
    return frozenset(slugs)


def historical_workstream_slugs(repo_root: Path) -> frozenset[str]:
    """Return the closed and historical workstream slugs for policy consumers."""

    return _historical_workstream_slugs(repo_root)


def _is_explicitly_historical_doc(
    repo_root: Path,
    path: Path,
    *,
    historical_workstreams: frozenset[str] | None = None,
) -> bool:
    relative = path.relative_to(repo_root)
    if len(relative.parts) < 2 or relative.parts[0] != "docs":
        return False
    category = relative.parts[1]
    if category in ALWAYS_HISTORICAL_DOC_DIRS:
        return True
    if category == "workstreams" and len(relative.parts) >= 3:
        if historical_workstreams is None:
            historical_workstreams = _historical_workstream_slugs(repo_root)
        if relative.parts[2] in historical_workstreams:
            return True
    try:
        text = path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return False
    metadata_prefix = "\n".join(text.splitlines()[:80])
    return any(
        re.search(pattern, metadata_prefix) is not None
        for pattern in EXPLICIT_HISTORICAL_DOC_PATTERNS
    )


def is_explicitly_historical_doc(
    repo_root: Path,
    path: Path,
    *,
    historical_workstreams: frozenset[str] | None = None,
) -> bool:
    """Classify a document using the shared historical-document policy."""

    return _is_explicitly_historical_doc(
        repo_root,
        path,
        historical_workstreams=historical_workstreams,
    )


def _is_scannable_path_location(root_name: str, relative: Path) -> bool:
    if any(part in EXCLUDED_TREE_DIRS for part in relative.parts):
        return False
    if root_name != "tools":
        return True
    if len(relative.parts) >= 2 and relative.parts[1] in EXCLUDED_TOOL_DIRS:
        return False
    return relative.name not in EXCLUDED_TOOL_FILES and not relative.name.startswith("test_")


def _is_scannable_file(
    repo_root: Path,
    root_name: str,
    path: Path,
    *,
    historical_workstreams: frozenset[str] = frozenset(),
) -> bool:
    if not path.is_file() or path.suffix not in TEXT_SUFFIXES:
        return False
    relative = path.relative_to(repo_root)
    if not _is_scannable_path_location(root_name, relative):
        return False
    if root_name == "docs" and _is_explicitly_historical_doc(
        repo_root,
        path,
        historical_workstreams=historical_workstreams,
    ):
        return False
    return True


def _iter_tree_files(repo_root: Path, root_name: str, base: Path) -> Iterable[Path]:
    for current, dirnames, filenames in os.walk(base):
        current_path = Path(current)
        try:
            relative = current_path.relative_to(repo_root)
        except ValueError:
            continue
        excluded = set(EXCLUDED_TREE_DIRS)
        if root_name == "tools" and relative == Path("tools"):
            excluded.update(EXCLUDED_TOOL_DIRS)
        dirnames[:] = [name for name in dirnames if name not in excluded]
        for filename in filenames:
            yield current_path / filename


def _iter_root_files(repo_root: Path, root_name: str) -> Iterable[Path]:
    base = repo_root if root_name == "." else repo_root / root_name
    if not base.exists():
        return
    candidates: Iterable[Path]
    if root_name == ".":
        candidates = (path for path in base.iterdir() if path.is_file())
    elif base.is_file():
        candidates = (base,)
    else:
        candidates = _iter_tree_files(repo_root, root_name, base)
    historical_workstreams = (
        _historical_workstream_slugs(repo_root) if root_name == "docs" else frozenset()
    )
    for path in candidates:
        if _is_scannable_file(
            repo_root,
            root_name,
            path,
            historical_workstreams=historical_workstreams,
        ):
            yield path


def scan_observations(repo_root: Path, roots: set[str]) -> list[Observation]:
    observations: list[Observation] = []
    seen_files: set[Path] = set()
    compiled = [(rule.rule, rule.regex, RULE_HINTS[rule.rule]) for rule in RULES]
    for root_name in sorted(roots):
        for path in _iter_root_files(repo_root, root_name):
            resolved = path.resolve()
            if resolved in seen_files:
                continue
            seen_files.add(resolved)
            text = path.read_text(encoding="utf-8", errors="replace")
            lines = text.splitlines()
            line_starts: list[int] = []
            offset = 0
            for line in text.splitlines(keepends=True):
                line_starts.append(offset)
                offset += len(line)
            for rule_name, regex, hints in compiled:
                if not any(hint in text for hint in hints):
                    continue
                matches = list(regex.finditer(text))
                if not matches:
                    continue
                fingerprints: list[str] = []
                first_line_index = bisect_right(line_starts, matches[0].start()) - 1
                for match in matches:
                    line_index = bisect_right(line_starts, match.start()) - 1
                    source_line = lines[line_index]
                    fingerprints.append(
                        callsite_fingerprint(rule_name, source_line, match.group(0))
                    )
                observations.append(
                    Observation(
                        root=root_name,
                        path=path.relative_to(repo_root),
                        rule=rule_name,
                        count=len(matches),
                        fingerprints=tuple(sorted(fingerprints)),
                        line_no=first_line_index + 1,
                        source=lines[first_line_index].strip(),
                    )
                )
    return observations


def _ledger_path(repo_root: Path) -> Path:
    return repo_root / LEDGER_RELATIVE_PATH


def load_ledger(path: Path) -> dict[str, Any]:
    return tomllib.loads(path.read_text(encoding="utf-8"))


def resolve_commit(repo_root: Path, git_ref: str) -> str:
    resolved = subprocess.run(
        ["git", "rev-parse", "--verify", f"{git_ref}^{{commit}}"],
        cwd=repo_root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    commit = resolved.stdout.strip()
    if resolved.returncode != 0 or re.fullmatch(r"[0-9a-f]{40}", commit) is None:
        raise ValueError(f"Git ref does not resolve to a canonical commit: {git_ref}")
    return commit


def load_ledger_at_ref(repo_root: Path, git_ref: str) -> dict[str, Any] | None:
    commit = resolve_commit(repo_root, git_ref)
    listed = subprocess.run(
        ["git", "ls-tree", "--name-only", commit, "--", LEDGER_RELATIVE_PATH.as_posix()],
        cwd=repo_root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    if listed.returncode != 0:
        raise ValueError(f"could not inspect the compare-ref ledger: {git_ref}")
    if not listed.stdout.strip():
        return None
    shown = subprocess.run(
        ["git", "show", f"{commit}:{LEDGER_RELATIVE_PATH.as_posix()}"],
        cwd=repo_root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    if shown.returncode != 0:
        raise ValueError(f"could not read the compare-ref ledger: {git_ref}")
    return tomllib.loads(shown.stdout)


def _tree_blobs_at_commit(repo_root: Path, commit: str) -> list[tuple[str, str]]:
    listed = subprocess.run(
        ["git", "ls-tree", "-r", "-z", commit],
        cwd=repo_root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if listed.returncode != 0:
        raise ValueError(f"could not enumerate baseline commit {commit}")
    blobs: list[tuple[str, str]] = []
    for record in listed.stdout.split(b"\0"):
        if not record:
            continue
        metadata, separator, raw_path = record.partition(b"\t")
        fields = metadata.split()
        if not separator or len(fields) != 3:
            raise ValueError(f"could not parse baseline tree entry in {commit}")
        mode, object_type, object_id = fields
        if mode == b"120000" or object_type != b"blob":
            continue
        path = raw_path.decode("utf-8", errors="surrogateescape")
        blobs.append((object_id.decode("ascii"), path))
    return blobs


def _path_belongs_to_scan_root(path: str, root_name: str) -> bool:
    candidate = Path(path)
    if root_name == ".":
        return len(candidate.parts) == 1
    root = Path(root_name)
    return candidate == root or root in candidate.parents


def scan_observations_at_commit(
    repo_root: Path,
    git_ref: str,
    roots: set[str],
) -> tuple[str, list[Observation]]:
    commit = resolve_commit(repo_root, git_ref)
    tree_blobs = _tree_blobs_at_commit(repo_root, commit)
    selected = [
        (object_id, path)
        for object_id, path in tree_blobs
        if Path(path).suffix in TEXT_SUFFIXES
        and any(
            _path_belongs_to_scan_root(path, root_name)
            and _is_scannable_path_location(root_name, Path(path))
            for root_name in roots
        )
    ]

    with tempfile.TemporaryDirectory(prefix="fret-legacy-surface-") as tmp:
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
                raise ValueError("could not open Git blob reader")
            try:
                for expected_id, path in selected:
                    process.stdin.write(f"{expected_id}\n".encode("ascii"))
                    process.stdin.flush()
                    header = process.stdout.readline().decode("ascii", errors="replace").strip()
                    fields = header.split()
                    if len(fields) != 3 or fields[0] != expected_id or fields[1] != "blob":
                        raise ValueError(f"could not read baseline blob {path}")
                    size = int(fields[2])
                    content = process.stdout.read(size)
                    if len(content) != size or process.stdout.read(1) != b"\n":
                        raise ValueError(f"baseline blob {path} was truncated")
                    relative = Path(path)
                    if relative.is_absolute() or ".." in relative.parts:
                        raise ValueError("baseline tree contains an unsafe path")
                    target = snapshot_root / relative
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_bytes(content)
                process.stdin.close()
                if process.wait() != 0:
                    error = process.stderr.read().decode("utf-8", errors="replace").strip()
                    raise ValueError(f"Git blob reader failed: {error}")
            finally:
                if not process.stdin.closed:
                    process.stdin.close()
                process.stdout.close()
                if process.stderr is not None:
                    process.stderr.close()
                if process.poll() is None:
                    process.kill()
                    process.wait()
        return commit, scan_observations(snapshot_root, roots)


def ensure_baseline_lineage(
    repo_root: Path,
    *,
    baseline_commit: str,
    compare_commit: str,
    initial_introduction: bool,
) -> None:
    head = resolve_commit(repo_root, "HEAD")

    def is_ancestor(older: str, newer: str) -> bool:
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

    if not is_ancestor(compare_commit, head):
        raise ValueError("comparison commit must be an ancestor of HEAD")
    if not is_ancestor(baseline_commit, head):
        raise ValueError("baseline_commit must be an ancestor of HEAD")
    if initial_introduction:
        if not is_ancestor(compare_commit, baseline_commit):
            raise ValueError(
                "initial ledger baseline_commit must descend from the comparison commit"
            )
    elif not is_ancestor(baseline_commit, compare_commit):
        raise ValueError("baseline_commit must be an ancestor of the comparison commit")


def _belongs_to_root(root_name: str, path: str) -> bool:
    candidate = Path(path)
    if candidate.is_absolute() or ".." in candidate.parts:
        return False
    if root_name == ".":
        return len(candidate.parts) == 1
    try:
        candidate.relative_to(Path(root_name))
        return True
    except ValueError:
        return False


def _parse_ledger(
    repo_root: Path,
    ledger: Mapping[str, Any],
    violations: list[LedgerViolation],
) -> tuple[dict[str, str], dict[tuple[str, str, str], AllowanceRecord]]:
    ledger_file = _ledger_path(repo_root)
    expected_fields = {
        "schema_version",
        "scanner_contract_version",
        "baseline_commit",
        "scanner_contract_sha256",
        "roots",
        "allowances",
    }
    if set(ledger) != expected_fields:
        violations.append(
            LedgerViolation(
                "legacy-surface-schema",
                f"ledger fields must be exactly {sorted(expected_fields)}",
                ledger_file,
            )
        )
    if ledger.get("schema_version") != SCHEMA_VERSION:
        violations.append(
            LedgerViolation(
                "legacy-surface-schema",
                f"schema_version must be {SCHEMA_VERSION}",
                ledger_file,
            )
        )
    if ledger.get("scanner_contract_version") != SCANNER_CONTRACT_VERSION:
        violations.append(
            LedgerViolation(
                "legacy-surface-schema",
                f"scanner_contract_version must be {SCANNER_CONTRACT_VERSION}",
                ledger_file,
            )
        )
    baseline_commit = ledger.get("baseline_commit")
    if (
        not isinstance(baseline_commit, str)
        or re.fullmatch(r"[0-9a-f]{40}", baseline_commit) is None
    ):
        violations.append(
            LedgerViolation(
                "legacy-surface-schema",
                "baseline_commit must be a full lowercase Git object ID",
                ledger_file,
            )
        )
    if ledger.get("scanner_contract_sha256") != scanner_contract_digest():
        violations.append(
            LedgerViolation(
                "legacy-surface-scanner-contract",
                "scanner contract digest drifted; coverage rules cannot change silently",
                ledger_file,
            )
        )

    root_states: dict[str, str] = {}
    roots = ledger.get("roots")
    if not isinstance(roots, list):
        violations.append(
            LedgerViolation(
                "legacy-surface-schema",
                "roots must be an array of tables",
                ledger_file,
            )
        )
        roots = []
    for entry in roots:
        if not isinstance(entry, dict) or set(entry) != {"path", "state"}:
            violations.append(
                LedgerViolation(
                    "legacy-surface-schema",
                    "each root requires exactly path and state",
                    ledger_file,
                )
            )
            continue
        path = entry.get("path")
        state = entry.get("state")
        if (
            not isinstance(path, str)
            or not path
            or Path(path).is_absolute()
            or ".." in Path(path).parts
        ):
            violations.append(
                LedgerViolation(
                    "legacy-surface-schema",
                    f"invalid root path {path!r}",
                    ledger_file,
                )
            )
            continue
        if state not in {"coexisting", "migrated"}:
            violations.append(
                LedgerViolation(
                    "legacy-surface-schema",
                    f"root {path!r} has invalid state {state!r}",
                    ledger_file,
                )
            )
            continue
        if path in root_states:
            violations.append(
                LedgerViolation(
                    "legacy-surface-schema",
                    f"root {path!r} is duplicated",
                    ledger_file,
                )
            )
        root_states[path] = state

    allowances: dict[tuple[str, str, str], AllowanceRecord] = {}
    allowance_entries = ledger.get("allowances")
    if not isinstance(allowance_entries, list):
        violations.append(
            LedgerViolation(
                "legacy-surface-schema",
                "allowances must be an array of tables",
                ledger_file,
            )
        )
        allowance_entries = []
    allowance_fields = {
        "root",
        "path",
        "rule",
        "baseline",
        "allowance",
        "baseline_fingerprints",
        "allowance_fingerprints",
    }
    for entry in allowance_entries:
        if not isinstance(entry, dict) or set(entry) != allowance_fields:
            violations.append(
                LedgerViolation(
                    "legacy-surface-schema",
                    f"each allowance requires exactly {sorted(allowance_fields)}",
                    ledger_file,
                )
            )
            continue
        root_name = entry.get("root")
        path = entry.get("path")
        rule = entry.get("rule")
        baseline = entry.get("baseline")
        allowance = entry.get("allowance")
        baseline_fingerprints = entry.get("baseline_fingerprints")
        allowance_fingerprints = entry.get("allowance_fingerprints")
        if not isinstance(root_name, str) or root_name not in root_states:
            violations.append(
                LedgerViolation(
                    "legacy-surface-schema",
                    f"allowance names unknown root {root_name!r}",
                    ledger_file,
                )
            )
            continue
        if not isinstance(path, str) or not _belongs_to_root(root_name, path):
            violations.append(
                LedgerViolation(
                    "legacy-surface-schema",
                    f"allowance path {path!r} does not belong to root {root_name!r}",
                    ledger_file,
                )
            )
            continue
        if not isinstance(rule, str) or rule not in RULE_BY_NAME:
            violations.append(
                LedgerViolation(
                    "legacy-surface-schema",
                    f"allowance names unknown rule {rule!r}",
                    ledger_file,
                )
            )
            continue
        if (
            not isinstance(baseline, int)
            or isinstance(baseline, bool)
            or baseline < 0
            or not isinstance(allowance, int)
            or isinstance(allowance, bool)
            or allowance < 0
        ):
            violations.append(
                LedgerViolation(
                    "legacy-surface-schema",
                    f"allowance counts for {path}:{rule} must be non-negative integers",
                    ledger_file,
                )
            )
            continue
        fingerprints_valid = True
        for name, values, expected_count in (
            ("baseline_fingerprints", baseline_fingerprints, baseline),
            ("allowance_fingerprints", allowance_fingerprints, allowance),
        ):
            if (
                not isinstance(values, list)
                or any(
                    not isinstance(value, str)
                    or re.fullmatch(r"[0-9a-f]{64}", value) is None
                    for value in values
                )
            ):
                violations.append(
                    LedgerViolation(
                        "legacy-surface-schema",
                        f"{name} for {path}:{rule} must contain lowercase SHA-256 values",
                        ledger_file,
                    )
                )
                fingerprints_valid = False
                continue
            if len(values) != expected_count:
                violations.append(
                    LedgerViolation(
                        "legacy-surface-schema",
                        f"{name} for {path}:{rule} must contain exactly {expected_count} values",
                        ledger_file,
                    )
                )
                fingerprints_valid = False
            if values != sorted(values):
                violations.append(
                    LedgerViolation(
                        "legacy-surface-schema",
                        f"{name} for {path}:{rule} must be sorted",
                        ledger_file,
                    )
                )
                fingerprints_valid = False

        baseline_values = (
            tuple(baseline_fingerprints) if isinstance(baseline_fingerprints, list) else ()
        )
        allowance_values = (
            tuple(allowance_fingerprints) if isinstance(allowance_fingerprints, list) else ()
        )
        if fingerprints_valid and not (
            Counter(allowance_values) <= Counter(baseline_values)
        ):
            violations.append(
                LedgerViolation(
                    "legacy-surface-baseline-growth",
                    f"allowance callsites for {path}:{rule} are not a subset of the baseline",
                    ledger_file,
                )
            )

        key = (root_name, path, rule)
        if key in allowances:
            violations.append(
                LedgerViolation(
                    "legacy-surface-schema",
                    f"allowance {key!r} is duplicated",
                    ledger_file,
                )
            )
        allowances[key] = AllowanceRecord(
            baseline=baseline,
            allowance=allowance,
            baseline_fingerprints=baseline_values,
            allowance_fingerprints=allowance_values,
        )
    return root_states, allowances


def aggregate_allowance_budget(
    allowances: Mapping[tuple[str, str, str], AllowanceRecord],
) -> Counter[tuple[str, str]]:
    budget: Counter[tuple[str, str]] = Counter()
    for (root_name, _path, rule), record in allowances.items():
        budget[(root_name, rule)] += record.allowance
    return budget


def committed_transition_allowance_budgets(
    repo_root: Path,
    *,
    compare_commit: str,
    transition_commit: str,
    required_roots: set[str],
) -> tuple[TransitionAllowanceBudgets, list[LedgerViolation]]:
    """Validate the v2 trust root and monotonic ledger stored in a transition commit."""

    ledger_file = _ledger_path(repo_root)
    violations: list[LedgerViolation] = []
    try:
        compare_ledger = load_ledger_at_ref(repo_root, compare_commit)
        transition_ledger = load_ledger_at_ref(repo_root, transition_commit)
    except (OSError, ValueError):
        violations.append(
            LedgerViolation(
                "legacy-surface-active-compare-untrusted",
                "transition commits contain an unreadable frozen v2 ledger",
                ledger_file,
            )
        )
        return TransitionAllowanceBudgets(Counter(), Counter()), violations
    if compare_ledger is None or transition_ledger is None:
        violations.append(
            LedgerViolation(
                "legacy-surface-active-compare-untrusted",
                "transition commits must both contain the frozen v2 ledger",
                ledger_file,
            )
        )
        return TransitionAllowanceBudgets(Counter(), Counter()), violations

    compare_parse_violations: list[LedgerViolation] = []
    compare_roots, compare_allowances = _parse_ledger(
        repo_root, compare_ledger, compare_parse_violations
    )
    transition_parse_violations: list[LedgerViolation] = []
    transition_roots, transition_allowances = _parse_ledger(
        repo_root, transition_ledger, transition_parse_violations
    )
    if compare_parse_violations or transition_parse_violations:
        violations.append(
            LedgerViolation(
                "legacy-surface-active-compare-untrusted",
                "transition v2 ledger is invalid under the frozen scanner contract",
                ledger_file,
            )
        )
        return TransitionAllowanceBudgets(Counter(), Counter()), violations

    _, compare_observations = scan_observations_at_commit(
        repo_root,
        compare_commit,
        required_roots | set(compare_roots) | set(transition_roots),
    )
    observed = {
        (item.root, item.path.as_posix(), item.rule): item
        for item in compare_observations
    }
    for key in sorted(set(observed) | set(compare_allowances)):
        item = observed.get(key)
        record = compare_allowances.get(key, AllowanceRecord(0, 0, (), ()))
        if (
            (item.count if item is not None else 0) != record.allowance
            or Counter(item.fingerprints if item is not None else ())
            != Counter(record.allowance_fingerprints)
        ):
            violations.append(
                LedgerViolation(
                    "legacy-surface-active-compare-untrusted",
                    f"compare-ref v2 callsite {key!r} does not match its allowance",
                    ledger_file,
                )
            )

    if transition_ledger.get("baseline_commit") != compare_ledger.get("baseline_commit"):
        violations.append(
            LedgerViolation(
                "legacy-surface-baseline-edited",
                "baseline_commit changed inside the U7 transition commit",
                ledger_file,
            )
        )
    for root_name, compare_state in compare_roots.items():
        current_state = transition_roots.get(root_name)
        if current_state is None:
            violations.append(
                LedgerViolation(
                    "legacy-surface-root-removed",
                    f"root record {root_name!r} cannot be removed during transition",
                    ledger_file,
                )
            )
        elif compare_state == "migrated" and current_state != "migrated":
            violations.append(
                LedgerViolation(
                    "legacy-surface-state-rollback",
                    f"root {root_name!r} cannot leave migrated state during transition",
                    ledger_file,
                )
            )
    for root_name in set(transition_roots) - set(compare_roots):
        has_nonzero = any(
            root == root_name and (record.baseline > 0 or record.allowance > 0)
            for (root, _path, _rule), record in transition_allowances.items()
        )
        if transition_roots[root_name] != "migrated" or has_nonzero:
            violations.append(
                LedgerViolation(
                    "legacy-surface-new-root-not-clean",
                    f"new transition root {root_name!r} must enter migrated and zero",
                    ledger_file,
                )
            )
    for root_name in sorted(required_roots - set(transition_roots)):
        violations.append(
            LedgerViolation(
                "legacy-surface-root-coverage",
                f"transition ledger is missing required root {root_name!r}",
                ledger_file,
            )
        )
    for key, compare_record in compare_allowances.items():
        current = transition_allowances.get(key)
        if current is None:
            violations.append(
                LedgerViolation(
                    "legacy-surface-baseline-entry-removed",
                    f"baseline audit entry {key!r} must remain during transition",
                    ledger_file,
                )
            )
            continue
        if (
            current.baseline != compare_record.baseline
            or Counter(current.baseline_fingerprints)
            != Counter(compare_record.baseline_fingerprints)
        ):
            violations.append(
                LedgerViolation(
                    "legacy-surface-baseline-edited",
                    f"baseline row {key!r} changed during transition",
                    ledger_file,
                )
            )
        if (
            current.allowance > compare_record.allowance
            or not (
                Counter(current.allowance_fingerprints)
                <= Counter(compare_record.allowance_fingerprints)
            )
        ):
            violations.append(
                LedgerViolation(
                    "legacy-surface-allowance-growth",
                    f"allowance row {key!r} grew during transition",
                    ledger_file,
                )
            )
    for key, record in transition_allowances.items():
        if key not in compare_allowances and (
            record.baseline != 0
            or record.allowance != 0
            or record.baseline_fingerprints
            or record.allowance_fingerprints
        ):
            violations.append(
                LedgerViolation(
                    "legacy-surface-new-allowance",
                    f"new transition allowance {key!r} must enter at zero",
                    ledger_file,
                )
            )
    return (
        TransitionAllowanceBudgets(
            compare=aggregate_allowance_budget(compare_allowances),
            current=aggregate_allowance_budget(transition_allowances),
        ),
        violations,
    )


def _resolve_trusted_checkpoint_binding_compare(
    repo_root: Path,
    requested_compare: str,
    checkpoint_roots: set[str],
    active_contract: Mapping[str, Any],
) -> tuple[str, LedgerViolation | None]:
    """Use the first full checkpoint binding when a PR base predates activation."""

    from vnext import legacy_surface_v3

    checkpoint_commit = active_contract.get("checkpoint_commit")
    if not isinstance(checkpoint_commit, str):
        return requested_compare, None
    pending_contract = legacy_surface_v3.load_active_contract_at_ref(
        sys.modules[__name__], repo_root, checkpoint_commit
    )
    if (
        pending_contract is None
        or pending_contract.get("mode")
        != legacy_surface_v3.PENDING_TRANSITION_MODE
    ):
        return requested_compare, None
    transition_compare = pending_contract.get("transition_compare_commit")
    if (
        not isinstance(transition_compare, str)
        or not legacy_surface_v3._is_ancestor(
            repo_root, requested_compare, transition_compare
        )
    ):
        return requested_compare, None

    history = subprocess.run(
        ["git", "rev-list", "--reverse", f"{checkpoint_commit}..HEAD"],
        cwd=repo_root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    ledger_path = repo_root / legacy_surface_v3.CHECKPOINT_LEDGER_RELATIVE_PATH
    if history.returncode != 0:
        return requested_compare, LedgerViolation(
            "legacy-surface-v3-checkpoint-binding-untrusted",
            "could not inspect checkpoint binding history",
            ledger_path,
        )

    try:
        _, baseline_observations = (
            legacy_surface_v3.scan_checkpoint_observations_at_commit(
                sys.modules[__name__],
                repo_root,
                checkpoint_commit,
                checkpoint_roots,
            )
        )
    except (OSError, ValueError):
        return requested_compare, LedgerViolation(
            "legacy-surface-v3-checkpoint-binding-untrusted",
            "could not reconstruct checkpoint baseline observations",
            ledger_path,
        )
    baseline = legacy_surface_v3._observation_map(baseline_observations)

    for candidate in history.stdout.splitlines():
        try:
            candidate_contract = legacy_surface_v3.load_active_contract_at_ref(
                sys.modules[__name__], repo_root, candidate
            )
        except (OSError, ValueError):
            return requested_compare, LedgerViolation(
                "legacy-surface-v3-checkpoint-binding-untrusted",
                "could not read checkpoint binding history",
                ledger_path,
            )
        if (
            candidate_contract is None
            or candidate_contract.get("mode") != legacy_surface_v3.CHECKPOINT_MODE
            or candidate_contract.get("checkpoint_commit") != checkpoint_commit
            or candidate_contract.get("checkpoint_ledger")
            != legacy_surface_v3.CHECKPOINT_LEDGER_RELATIVE_PATH.as_posix()
        ):
            continue
        if legacy_surface_v3._validate_active_contract_data(candidate_contract) is not None:
            return requested_compare, LedgerViolation(
                "legacy-surface-v3-checkpoint-binding-untrusted",
                "the first checkpoint binding contract is invalid",
                ledger_path,
            )
        try:
            candidate_ledger = legacy_surface_v3.load_checkpoint_ledger_at_ref(
                sys.modules[__name__], repo_root, candidate
            )
        except (OSError, ValueError):
            return requested_compare, LedgerViolation(
                "legacy-surface-v3-checkpoint-binding-untrusted",
                "the first checkpoint binding ledger is unreadable",
                ledger_path,
            )
        if candidate_ledger is None:
            continue
        records, schema_violations = legacy_surface_v3._parse_checkpoint_ledger(
            sys.modules[__name__],
            repo_root,
            candidate_ledger,
            expected_checkpoint=checkpoint_commit,
            roots=checkpoint_roots,
        )
        if schema_violations:
            return requested_compare, LedgerViolation(
                "legacy-surface-v3-checkpoint-binding-untrusted",
                "the first checkpoint binding ledger is invalid",
                ledger_path,
            )
        try:
            _, candidate_observations = (
                legacy_surface_v3.scan_checkpoint_observations_at_commit(
                    sys.modules[__name__],
                    repo_root,
                    candidate,
                    checkpoint_roots,
                )
            )
        except (OSError, ValueError):
            return requested_compare, LedgerViolation(
                "legacy-surface-v3-checkpoint-binding-untrusted",
                "could not reconstruct the first checkpoint binding source tree",
                ledger_path,
            )
        candidate_observed = legacy_surface_v3._observation_map(candidate_observations)
        for key in sorted(set(baseline) | set(records) | set(candidate_observed)):
            observation = baseline.get(key)
            record = records.get(key)
            candidate_observation = candidate_observed.get(key)
            if (
                observation is None
                or record is None
                or candidate_observation is None
                or candidate_observation.count != observation.count
                or Counter(candidate_observation.fingerprints)
                != Counter(observation.fingerprints)
                or record.baseline != observation.count
                or record.allowance != observation.count
                or Counter(record.baseline_fingerprints)
                != Counter(observation.fingerprints)
                or Counter(record.allowance_fingerprints)
                != Counter(observation.fingerprints)
            ):
                return requested_compare, LedgerViolation(
                    "legacy-surface-v3-checkpoint-binding-untrusted",
                    "the first checkpoint binding must retain its complete baseline",
                    ledger_path,
                )
        return candidate, None

    return requested_compare, LedgerViolation(
        "legacy-surface-v3-checkpoint-binding-untrusted",
        "no committed checkpoint binding exists after the pending checkpoint",
        ledger_path,
    )


def check_ledger(
    repo_root: Path,
    ledger: Mapping[str, Any],
    *,
    required_roots: set[str],
    compare_ledger: Mapping[str, Any] | None = None,
    baseline_observations: Sequence[Observation] | None = None,
    compare_commit: str | None = None,
) -> list[LedgerViolation]:
    violations: list[LedgerViolation] = []
    root_states, allowances = _parse_ledger(repo_root, ledger, violations)
    ledger_file = _ledger_path(repo_root)

    missing_roots = sorted(required_roots - set(root_states))
    if missing_roots:
        violations.append(
            LedgerViolation(
                "legacy-surface-root-coverage",
                f"root coverage drifted (missing={missing_roots})",
                ledger_file,
            )
        )

    for root_name in sorted(set(root_states) - required_roots):
        nonzero_allowances = [
            key
            for key, record in allowances.items()
            if key[0] == root_name and record.allowance > 0
        ]
        root_path = repo_root if root_name == "." else repo_root / root_name
        if (
            root_states[root_name] != "migrated"
            or root_path.exists()
            or nonzero_allowances
        ):
            violations.append(
                LedgerViolation(
                    "legacy-surface-root-tombstone",
                    f"retired root {root_name!r} must be migrated, absent, "
                    "and have zero allowances",
                    ledger_file,
                )
            )

    from vnext import legacy_surface_v3

    active_contract_path = repo_root / legacy_surface_v3.CONTRACT_RELATIVE_PATH
    active_contract_committed = False
    if compare_commit is not None and not active_contract_path.is_file():
        active_contract_committed = legacy_surface_v3.active_contract_was_committed(
            repo_root
        )
    active_transition = compare_commit is not None and (
        active_contract_path.is_file() or active_contract_committed
    )
    observations: list[Observation] = []
    active_observed_roots: set[str] = set()
    if active_transition:
        contract_error = legacy_surface_v3.validate_contract(repo_root)
        if contract_error is not None:
            violations.append(
                LedgerViolation(
                    "legacy-surface-active-scanner-contract",
                    contract_error,
                    repo_root / legacy_surface_v3.CONTRACT_RELATIVE_PATH,
                )
            )
            violations.append(
                LedgerViolation(
                    "legacy-surface-active-scan-skipped",
                    "active v3 scan was skipped because its scanner contract is invalid",
                    repo_root / legacy_surface_v3.CONTRACT_RELATIVE_PATH,
                )
            )
        else:
            active_contract = legacy_surface_v3.load_active_contract(repo_root)
            active_mode = active_contract["mode"]
            if active_mode == legacy_surface_v3.PENDING_TRANSITION_MODE:
                transition_compare = active_contract["transition_compare_commit"]
                head = resolve_commit(repo_root, "HEAD")
                if not legacy_surface_v3._is_ancestor(
                    repo_root, compare_commit, transition_compare
                ):
                    violations.append(
                        LedgerViolation(
                            "legacy-surface-active-compare-lineage",
                            "the caller comparison commit must be an ancestor of the pinned "
                            "U7 transition base",
                            repo_root / legacy_surface_v3.CONTRACT_RELATIVE_PATH,
                        )
                    )
                if not legacy_surface_v3._is_ancestor(
                    repo_root, transition_compare, head
                ):
                    violations.append(
                        LedgerViolation(
                            "legacy-surface-active-transition-lineage",
                            "the pinned U7 transition base must be an ancestor of HEAD",
                            repo_root / legacy_surface_v3.CONTRACT_RELATIVE_PATH,
                        )
                    )

                transition_ledger_error = False
                try:
                    transition_ledger = load_ledger_at_ref(
                        repo_root, transition_compare
                    )
                except (OSError, ValueError):
                    transition_ledger = None
                    transition_ledger_error = True
                transition_parse_violations: list[LedgerViolation] = []
                if transition_ledger is None:
                    transition_roots: dict[str, str] = {}
                    violations.append(
                        LedgerViolation(
                            "legacy-surface-active-compare-untrusted",
                            (
                                "the pinned U7 transition-base v2 ledger is unreadable"
                                if transition_ledger_error
                                else "the pinned U7 transition base has no frozen v2 ledger"
                            ),
                            ledger_file,
                        )
                    )
                else:
                    transition_roots, _transition_allowances = _parse_ledger(
                        repo_root,
                        transition_ledger,
                        transition_parse_violations,
                    )
                    if transition_parse_violations:
                        violations.append(
                            LedgerViolation(
                                "legacy-surface-active-compare-untrusted",
                                "the pinned U7 transition-base ledger is invalid under the "
                                "frozen v2 scanner contract",
                                ledger_file,
                            )
                        )

                transition_budgets = TransitionAllowanceBudgets(
                    Counter(), Counter()
                )
                trust_violations: list[LedgerViolation] = []
                if transition_ledger is not None and not transition_parse_violations:
                    transition_budgets, trust_violations = (
                        committed_transition_allowance_budgets(
                            repo_root,
                            compare_commit=transition_compare,
                            transition_commit=transition_compare,
                            required_roots=set(transition_roots),
                        )
                    )
                    violations.extend(trust_violations)

                active_files = legacy_surface_v3.scan_tree(
                    sys.modules[__name__], repo_root, set(root_states)
                )
                active_observed_roots = {
                    active_file.root for active_file in active_files.values()
                }
                if transition_ledger is not None and not (
                    transition_parse_violations or trust_violations
                ):
                    violations.extend(
                        legacy_surface_v3.check_transition(
                            sys.modules[__name__],
                            repo_root,
                            transition_compare,
                            set(root_states),
                            current_files=active_files,
                            allowance_budget=aggregate_allowance_budget(allowances),
                            transition_allowance_budget=transition_budgets.compare,
                        )
                    )
                else:
                    violations.append(
                        LedgerViolation(
                            "legacy-surface-active-scan-skipped",
                            "active v3 transition scan was skipped because its pinned v2 "
                            "trust root is invalid",
                            ledger_file,
                        )
                    )

                # Pending mode is intentionally non-green. This diagnostic is appended
                # after the real transition scan so it can never hide growth.
                violations.append(
                    LedgerViolation(
                        "legacy-surface-active-checkpoint-required",
                        "the validated U7 transition must be bound to an immutable v3 "
                        "checkpoint before the surface gate can pass",
                        repo_root / legacy_surface_v3.CONTRACT_RELATIVE_PATH,
                    )
                )
            else:
                active_files = legacy_surface_v3.scan_tree(
                    sys.modules[__name__], repo_root, set(root_states)
                )
                checkpoint_roots = legacy_surface_v3.required_roots_at_commit(
                    sys.modules[__name__],
                    repo_root,
                    active_contract["checkpoint_commit"],
                )
                checkpoint_compare, binding_violation = (
                    _resolve_trusted_checkpoint_binding_compare(
                        repo_root,
                        compare_commit,
                        checkpoint_roots,
                        active_contract,
                    )
                )
                if binding_violation is not None:
                    violations.append(binding_violation)
                violations.extend(
                    legacy_surface_v3.check_checkpoint(
                        sys.modules[__name__],
                        repo_root,
                        checkpoint_compare,
                        checkpoint_roots,
                        active_contract,
                        current_files=active_files,
                    )
                )
                active_observed_roots = {
                    active_file.root for active_file in active_files.values()
                }
    else:
        observations = scan_observations(repo_root, set(root_states))
        observed = {
            (item.root, item.path.as_posix(), item.rule): item for item in observations
        }
        for key in sorted(set(observed) | set(allowances)):
            item = observed.get(key)
            observed_count = item.count if item is not None else 0
            record = allowances.get(key, AllowanceRecord(0, 0, (), ()))
            path = repo_root / key[1]
            line_no = item.line_no if item is not None else 1
            source = item.source if item is not None else ""
            if record.allowance > record.baseline:
                violations.append(
                    LedgerViolation(
                        "legacy-surface-baseline-growth",
                        f"{key[2]} allowance {record.allowance} exceeds frozen "
                        f"baseline {record.baseline}",
                        path,
                        line_no,
                        source,
                    )
                )
            if observed_count != record.allowance:
                violations.append(
                    LedgerViolation(
                        "legacy-surface-observed-count",
                        f"{key[2]} observed {observed_count}, ledger allowance is {record.allowance}",
                        path,
                        line_no,
                        source,
                    )
                )
            observed_fingerprints = item.fingerprints if item is not None else ()
            if Counter(observed_fingerprints) != Counter(record.allowance_fingerprints):
                violations.append(
                    LedgerViolation(
                        "legacy-surface-callsite-replaced",
                        f"{key[2]} callsite fingerprints differ from the frozen allowance",
                        path,
                        line_no,
                        source,
                    )
                )

    positive_allowance_roots = {
        root_name
        for (root_name, _, _), record in allowances.items()
        if record.allowance > 0
    }
    observed_roots = (
        active_observed_roots
        if active_transition
        else {item.root for item in observations}
    )
    for root_name, state in root_states.items():
        if state == "migrated":
            if root_name in observed_roots:
                violations.append(
                    LedgerViolation(
                        "legacy-surface-migrated-root",
                        f"migrated root {root_name!r} contains retired surface names",
                        repo_root / root_name,
                    )
                )
            if root_name in positive_allowance_roots:
                violations.append(
                    LedgerViolation(
                        "legacy-surface-migrated-allowance",
                        f"migrated root {root_name!r} retains a non-zero allowance",
                        ledger_file,
                    )
                )
        elif (
            not active_transition
            and root_name not in observed_roots
            and root_name not in positive_allowance_roots
        ):
            violations.append(
                LedgerViolation(
                    "legacy-surface-empty-coexisting-root",
                    f"coexisting root {root_name!r} is already clean and must be marked migrated",
                    ledger_file,
                )
            )

    if baseline_observations is not None:
        frozen = {
            (item.root, item.path.as_posix(), item.rule): item
            for item in baseline_observations
        }
        positive_baselines = {
            key: record for key, record in allowances.items() if record.baseline > 0
        }
        for key in sorted(set(frozen) | set(positive_baselines)):
            item = frozen.get(key)
            record = positive_baselines.get(key)
            if (
                item is None
                or record is None
                or item.count != record.baseline
                or Counter(item.fingerprints) != Counter(record.baseline_fingerprints)
            ):
                violations.append(
                    LedgerViolation(
                        "legacy-surface-baseline-content",
                        f"frozen baseline row {key!r} does not match baseline_commit blobs",
                        ledger_file,
                    )
                )

    if compare_ledger is not None:
        compare_violations: list[LedgerViolation] = []
        base_roots, base_allowances = _parse_ledger(repo_root, compare_ledger, compare_violations)
        if compare_violations:
            violations.append(
                LedgerViolation(
                    "legacy-surface-compare-schema",
                    "compare-ref ledger is invalid against the current rule registry",
                    ledger_file,
                )
            )
        if ledger.get("baseline_commit") != compare_ledger.get("baseline_commit"):
            violations.append(
                LedgerViolation(
                    "legacy-surface-baseline-edited",
                    "baseline_commit changed relative to the compare ref",
                    ledger_file,
                )
            )
        for root_name, base_state in base_roots.items():
            current_state = root_states.get(root_name)
            if current_state is None:
                violations.append(
                    LedgerViolation(
                        "legacy-surface-root-removed",
                        f"root record {root_name!r} cannot be removed from the audit ledger",
                        ledger_file,
                    )
                )
            elif base_state == "migrated" and current_state != "migrated":
                violations.append(
                    LedgerViolation(
                        "legacy-surface-state-rollback",
                        f"root {root_name!r} cannot move from migrated back to coexisting",
                        ledger_file,
                    )
                )
        for root_name in set(root_states) - set(base_roots):
            has_nonzero = any(
                root == root_name and (record.baseline > 0 or record.allowance > 0)
                for (root, _, _), record in allowances.items()
            )
            if root_states[root_name] != "migrated" or has_nonzero:
                violations.append(
                    LedgerViolation(
                        "legacy-surface-new-root-not-clean",
                        f"new root {root_name!r} must enter migrated with zero "
                        "baseline and allowance",
                        ledger_file,
                    )
                )
        for key, base_record in base_allowances.items():
            current = allowances.get(key)
            if current is None:
                violations.append(
                    LedgerViolation(
                        "legacy-surface-baseline-entry-removed",
                        f"baseline audit entry {key!r} must remain after its "
                        "allowance reaches zero",
                        ledger_file,
                    )
                )
                continue
            if (
                current.baseline != base_record.baseline
                or Counter(current.baseline_fingerprints)
                != Counter(base_record.baseline_fingerprints)
            ):
                violations.append(
                    LedgerViolation(
                        "legacy-surface-baseline-edited",
                        f"baseline count or callsites for {key!r} changed",
                        ledger_file,
                    )
                )
            if current.allowance > base_record.allowance:
                violations.append(
                    LedgerViolation(
                        "legacy-surface-allowance-growth",
                        f"allowance for {key!r} grew from {base_record.allowance} "
                        f"to {current.allowance}",
                        ledger_file,
                    )
                )
            if not (
                Counter(current.allowance_fingerprints)
                <= Counter(base_record.allowance_fingerprints)
            ):
                violations.append(
                    LedgerViolation(
                        "legacy-surface-allowance-fingerprint-growth",
                        f"allowance callsites for {key!r} are not a subset of the compare ref",
                        ledger_file,
                    )
                )
        for key, record in allowances.items():
            if key not in base_allowances and (
                record.baseline != 0
                or record.allowance != 0
                or record.baseline_fingerprints
                or record.allowance_fingerprints
            ):
                violations.append(
                    LedgerViolation(
                        "legacy-surface-new-allowance",
                        f"new allowance entry {key!r} must start at zero",
                        ledger_file,
                    )
                )

    return violations


def render_initial_ledger(repo_root: Path, baseline_commit: str) -> str:
    required_roots = required_roots_from_disposition(repo_root)
    canonical_commit, observations = scan_observations_at_commit(
        repo_root,
        baseline_commit,
        required_roots,
    )
    roots_with_observations = {item.root for item in observations}
    lines = [
        f"schema_version = {SCHEMA_VERSION}",
        f"scanner_contract_version = {SCANNER_CONTRACT_VERSION}",
        f"baseline_commit = {json.dumps(canonical_commit)}",
        f"scanner_contract_sha256 = {json.dumps(scanner_contract_digest())}",
        "",
        "# Generated once by tools/generate_legacy_surface_baseline.py. During migration, only",
        "# `allowance`, `allowance_fingerprints`, and root `state` may shrink. Baseline rows",
        "# and baseline fingerprints remain immutable audit evidence tied to baseline_commit.",
    ]
    for root_name in sorted(required_roots):
        state = "coexisting" if root_name in roots_with_observations else "migrated"
        lines.extend(
            [
                "",
                "[[roots]]",
                f"path = {json.dumps(root_name)}",
                f"state = {json.dumps(state)}",
            ]
        )
    for item in sorted(
        observations,
        key=lambda value: (value.root, value.path.as_posix(), value.rule),
    ):
        lines.extend(
            [
                "",
                "[[allowances]]",
                f"root = {json.dumps(item.root)}",
                f"path = {json.dumps(item.path.as_posix())}",
                f"rule = {json.dumps(item.rule)}",
                f"baseline = {item.count}",
                f"allowance = {item.count}",
                "baseline_fingerprints = [",
                *(f"  {json.dumps(value)}," for value in item.fingerprints),
                "]",
                "allowance_fingerprints = [",
                *(f"  {json.dumps(value)}," for value in item.fingerprints),
                "]",
            ]
        )
    return "\n".join(lines) + "\n"
