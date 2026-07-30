"""Monotonic aggregate gate for the pre-vNext Fret surface."""

from __future__ import annotations

import ast
import hashlib
import inspect
import json
import os
import re
import subprocess
import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable, Mapping, Sequence

from vnext.rust_source import (
    mask_cfg_test_items,
    mask_comments_literals_and_cfg_test_items,
)
from vnext_mechanism_baseline.snapshots import (
    BaselineRefError,
    resolve_commit as resolve_snapshot_commit,
)
from vnext_topology.ledger import load_disposition


FIXED_SCAN_ROOTS = frozenset({".", ".github", "docs", "tools"})
TEXT_SUFFIXES = frozenset(
    {".json", ".md", ".ps1", ".py", ".rs", ".sh", ".toml", ".txt", ".yaml", ".yml"}
)
EXPLICIT_HISTORICAL_DOC_PATTERNS = (
    r"(?im)^\s*Status\s*:\s*Superseded\b",
    r'(?im)^\s*"status"\s*:\s*"superseded"\s*,?\s*$',
    r"(?im)^\s*artifact_role\s*:\s*historical\s*$",
    r"(?im)^\s*status\s*:\s*superseded\s*$",
    r"(?im)^\s*superseded_by\s*:\s*\S+\s*$",
)
EXCLUDED_TREE_DIRS = frozenset({".git", "__pycache__", "repo-ref", "target"})
EXCLUDED_PATH_PREFIXES = (("docs", "archive"), ("docs", "workstreams"))
EXCLUDED_TOOL_DIRS = frozenset({"fixtures", "vnext", "vnext_topology"})
EXCLUDED_TOOL_FILES = frozenset(
    {
        "_legacy_surface_policy.py",
        "check_layering.py",
        "check_surface_policy.py",
        "check_vnext_topology.py",
        "test_check_layering.py",
        "test_check_vnext_topology.py",
    }
)
SCAFFOLD_TEMPLATE_PATH = Path("crates/fretboard/src/scaffold/templates.rs")
HISTORICAL_METADATA_LINE_LIMIT = 80
DEFAULT_RUST_MASKING = "comments-literals-and-cfg-test-items"
SCAFFOLD_RUST_MASKING = "cfg-test-items-only"
ROOT_OWNERSHIP_SEMANTICS = "longest-exact-root-prefix;dot-owns-top-level-files-only"
COUNTING_SEMANTICS = "non-overlapping-regex-matches-grouped-by-owning-root-and-rule"
LEGACY_RULE_CONTRACT_PATH = Path("tools/vnext/legacy_surface_contract.toml")
_SHA256_RE = re.compile(r"[0-9a-f]{64}")
_SCANNER_BEHAVIOR_FUNCTIONS = (
    "required_roots_from_disposition",
    "_is_explicitly_historical_text",
    "_owning_root",
    "_is_scannable_path",
    "_should_prune_directory",
    "_iter_worktree_files",
    "_source_for_scan",
    "_merge_text_counts",
    "scan_surface_counts",
    "_tree_blobs_at_commit",
    "_read_git_blobs",
    "scan_surface_counts_at_commit",
    "_changed_worktree_paths",
    "_changed_surface_deltas",
    "_growth_violations",
    "compare_surface_counts",
)


@dataclass(frozen=True)
class LegacyRule:
    name: str
    pattern: str
    rust_pattern: str | None = None

    @property
    def text_regex(self) -> re.Pattern[str]:
        # Legacy names may contain spaces, but never cross a source line.
        return re.compile(self.pattern.replace(r"\s", r"[^\S\r\n]"))

    @property
    def rust_regex(self) -> re.Pattern[str]:
        pattern = self.pattern if self.rust_pattern is None else self.rust_pattern
        return re.compile(pattern.replace(r"\s", r"[^\S\r\n]"))


@dataclass(frozen=True)
class SurfaceCount:
    count: int
    path: Path
    line_no: int
    source: str


@dataclass(frozen=True)
class LegacySurfaceViolation:
    rule: str
    message: str
    path: Path
    line_no: int = 1
    source: str = ""


def crate_name_pattern(name: str) -> str:
    variants = {re.escape(name), re.escape(name.replace("-", "_"))}
    return rf"(?<![A-Za-z0-9_-])(?:{'|'.join(sorted(variants))})(?![A-Za-z0-9_-])"


def legacy_app_ui_rust_pattern() -> str:
    generic = r"\bAppUi\s*(?:::)?\s*<"
    return (
        rf"(?:->|[:=,(<\[&|]|\b(?:as|for|impl)\b)\s*{generic}|"
        r"\bAppUi\s*::\s*<|"
        r"\bpub\s+use\b[^;]*\bAppUi\b|"
        r"\bpub\s+type\s+AppUi\b[^=;]*=|"
        r"\bpub\s+type\b[^=;]*=[^;]*\bAppUi\b"
    )


def legacy_app_ui_text_pattern() -> str:
    generic = r"AppUi\s*(?:::)?\s*<"
    return (
        rf"\b(?:fret|fret_app)(?:::[A-Za-z_][A-Za-z0-9_]*)*::{generic}|"
        rf"`\s*{generic}|"
        rf"(?m:^\s*{generic})|"
        r"\b(?:pub\s+)?use\b[^;]*\bAppUi\b|"
        r"\bpub\s+type\s+AppUi\b[^=;]*=|"
        r"\bpub\s+type\b[^=;]*=[^;]*\bAppUi\b"
    )


def legacy_model_pattern(*, rust: bool) -> str:
    qualified = (
        r"\b(?:fret|fret_app|fret_runtime)"
        r"(?:::[A-Za-z_][A-Za-z0-9_]*)*::Model\s*(?:::)?\s*<"
    )
    explicit = (
        r"\b(?:pub\s+)?use\s+(?:fret|fret_app|fret_runtime)(?:::[^;]*)?\bModel\b|"
        r"\bpub\s+use\b[^;]*\bModel\b|"
        r"\bpub\s+type\s+Model\b[^=;]*="
    )
    turbofish = r"|\bModel\s*::\s*<" if rust else ""
    return qualified + "|" + explicit + turbofish


_COMPAT_CRATES = (
    "fret-app",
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
RULES: tuple[LegacyRule, ...] = (
    LegacyRule(
        "authoring.app-ui",
        legacy_app_ui_text_pattern(),
        rust_pattern=legacy_app_ui_rust_pattern(),
    ),
    LegacyRule("authoring.ui-child", r"\bUiChild\b"),
    LegacyRule("authoring.into-ui-element", r"\bIntoUiElement(?:InExt)?\b"),
    LegacyRule("authoring.ui-builder", r"\bUiBuilder\b"),
    LegacyRule("authoring.ui-patch-target", r"\bUiPatchTarget\b"),
    LegacyRule(
        "authoring.render-trait",
        r"\b(?:pub\s+)?trait\s+Render\b|"
        r"\bimpl(?:\s*<[^\n>]*>)?\s+Render(?:\s*<[^\n>]*>)?\s+for\b",
    ),
    LegacyRule(
        "state.model",
        legacy_model_pattern(rust=False),
        rust_pattern=legacy_model_pattern(rust=True),
    ),
    LegacyRule("state.weak-model", r"\bWeakModel\b"),
    LegacyRule("state.model-store", r"\bModelStore\b"),
    LegacyRule("state.local-state", r"\bLocalState\b"),
    LegacyRule(
        "state.global-type",
        r"\b(?:Global|GlobalMut)\b",
    ),
    LegacyRule(
        "state.global-api",
        r"\.\s*(?:set_global|remove_global|try_global|global_mut|global)\s*(?:<|\()",
    ),
    LegacyRule("extension.plugin-registrar", r"\bPluginRegistrar\b"),
    LegacyRule(
        "extension.plugin-trait",
        r"\b(?:pub\s+)?trait\s+Plugin\b|"
        r"\bimpl(?:\s*<[^\n>]*>)?\s+Plugin(?:\s*<[^\n>]*>)?\s+for\b",
    ),
    LegacyRule("extension.install-into-app", r"\bInstallIntoApp\b"),
    LegacyRule("host.ui-host", r"\bUiHost\b"),
    LegacyRule("host.fn-driver", r"\bFnDriver\b"),
    LegacyRule("host.ui-app-driver", r"\bUiAppDriver\b"),
    LegacyRule("host.winit-app-driver", r"\bWinitAppDriver\b"),
    LegacyRule("host.fret-app", r"\bFretApp\b"),
    LegacyRule("host.ui-tree-generic", r"\bUiTree\b"),
    LegacyRule("host.element-context-generic", r"\bElementContext\b"),
    LegacyRule("host.widget-generic", r"\bWidget\b"),
    *(LegacyRule(f"compat.{name}", crate_name_pattern(name)) for name in _COMPAT_CRATES),
)
RULE_HINTS: Mapping[str, tuple[str, ...]] = {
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
        for name in _COMPAT_CRATES
    },
}
if set(RULE_HINTS) != {rule.name for rule in RULES}:
    raise RuntimeError("every legacy-surface rule must declare exact prefilter hints")
_COMPILED_RULES = tuple(
    (rule.name, rule.text_regex, rule.rust_regex, RULE_HINTS[rule.name])
    for rule in RULES
)


def legacy_rule_contract_entries() -> dict[str, str]:
    """Return the immutable digest for each active migration rule."""

    return {
        rule.name: hashlib.sha256(
            "\0".join(
                (
                    (rule.pattern, *RULE_HINTS[rule.name])
                    if rule.rust_pattern is None
                    else (rule.pattern, rule.rust_pattern, *RULE_HINTS[rule.name])
                )
            ).encode("utf-8")
        ).hexdigest()
        for rule in RULES
    }


def _scanner_implementation_digests() -> dict[str, str]:
    digests = {}
    for name in _SCANNER_BEHAVIOR_FUNCTIONS:
        function = globals().get(name)
        try:
            syntax = ast.dump(
                ast.parse(inspect.getsource(function)),
                annotate_fields=True,
                include_attributes=False,
            )
        except (OSError, TypeError):
            syntax = f"unavailable:{type(function).__module__}.{type(function).__qualname__}"
        digests[name] = hashlib.sha256(syntax.encode("utf-8")).hexdigest()
    return digests


def legacy_scanner_contract_digest() -> str:
    """Bind the temporary gate to its path, masking, ownership, and count semantics."""

    contract = {
        "roots": {
            "dynamic": "tools/vnext/package_disposition.toml:packages.*.path",
            "fixed": sorted(FIXED_SCAN_ROOTS),
            "ownership": ROOT_OWNERSHIP_SEMANTICS,
        },
        "paths": {
            "suffixes": sorted(TEXT_SUFFIXES),
            "excluded_tree_dirs": sorted(EXCLUDED_TREE_DIRS),
            "excluded_prefixes": [list(prefix) for prefix in EXCLUDED_PATH_PREFIXES],
            "excluded_tool_dirs": sorted(EXCLUDED_TOOL_DIRS),
            "excluded_tool_files": sorted(EXCLUDED_TOOL_FILES),
            "excluded_tool_file_prefix": "test_",
            "symlinks": "excluded",
            "inventory": "git-tracked-and-untracked;filesystem-fallback-for-fixtures",
        },
        "historical": {
            "metadata_line_limit": HISTORICAL_METADATA_LINE_LIMIT,
            "patterns": list(EXPLICIT_HISTORICAL_DOC_PATTERNS),
        },
        "rust_masking": {
            "default": DEFAULT_RUST_MASKING,
            "scaffold": SCAFFOLD_RUST_MASKING,
            "scaffold_path": SCAFFOLD_TEMPLATE_PATH.as_posix(),
        },
        "counting": COUNTING_SEMANTICS,
        "implementation": _scanner_implementation_digests(),
        "semantic_probe": _scanner_semantic_probe(),
    }
    encoded = json.dumps(contract, sort_keys=True, separators=(",", ":")).encode()
    return hashlib.sha256(encoded).hexdigest()


@dataclass(frozen=True)
class LegacySurfaceContract:
    scanner_digest: str
    rules: dict[str, str]


def _load_rule_contract(text: str, *, source: str) -> LegacySurfaceContract:
    try:
        data = tomllib.loads(text)
    except tomllib.TOMLDecodeError as error:
        raise ValueError(f"invalid legacy rule contract {source}: {error}") from error
    if data.get("schema_version") != 1:
        raise ValueError(f"legacy rule contract {source} must use schema_version = 1")
    scanner = data.get("scanner")
    scanner_digest = scanner.get("digest") if isinstance(scanner, dict) else None
    if not isinstance(scanner_digest, str) or not _SHA256_RE.fullmatch(scanner_digest):
        raise ValueError(
            f"legacy rule contract {source} must declare scanner.digest as a lowercase SHA-256"
        )
    rules = data.get("rules")
    if not isinstance(rules, dict) or not rules:
        raise ValueError(f"legacy rule contract {source} must declare a non-empty rules table")
    if not all(
        isinstance(name, str)
        and isinstance(digest, str)
        and _SHA256_RE.fullmatch(digest)
        for name, digest in rules.items()
    ):
        raise ValueError(
            f"legacy rule contract {source} must map rule names to lowercase SHA-256 digests"
        )
    return LegacySurfaceContract(scanner_digest=scanner_digest, rules=dict(rules))


def required_roots_from_disposition(repo_root: Path) -> set[str]:
    disposition_path = repo_root / "tools/vnext/package_disposition.toml"
    data = load_disposition(disposition_path)
    roots = {
        entry["path"]
        for entry in data.get("packages", {}).values()
        if isinstance(entry, dict) and isinstance(entry.get("path"), str)
    }
    roots.update(FIXED_SCAN_ROOTS)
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


def _is_explicitly_historical_text(relative: Path, text: str) -> bool:
    if relative.parts[:2] == ("docs", "archive"):
        return True
    if not relative.parts or relative.parts[0] != "docs":
        return False
    metadata_prefix = "\n".join(text.splitlines()[:HISTORICAL_METADATA_LINE_LIMIT])
    return any(
        re.search(pattern, metadata_prefix) is not None
        for pattern in EXPLICIT_HISTORICAL_DOC_PATTERNS
    )


def is_explicitly_historical_doc(repo_root: Path, path: Path) -> bool:
    """Return whether a public document is explicitly retained as history."""

    relative = path.relative_to(repo_root)
    try:
        text = path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return False
    return _is_explicitly_historical_text(relative, text)


def _owning_root(relative: Path, roots: set[str]) -> str | None:
    parts = relative.parts
    for end in range(len(parts), 0, -1):
        candidate = "/".join(parts[:end])
        if candidate in roots:
            return candidate
    if "." in roots and len(parts) == 1:
        return "."
    return None


def _is_scannable_path(relative: Path, root_name: str) -> bool:
    if relative.suffix not in TEXT_SUFFIXES:
        return False
    if any(part in EXCLUDED_TREE_DIRS for part in relative.parts):
        return False
    if any(relative.parts[: len(prefix)] == prefix for prefix in EXCLUDED_PATH_PREFIXES):
        return False
    if root_name != "tools":
        return True
    if len(relative.parts) >= 2 and relative.parts[1] in EXCLUDED_TOOL_DIRS:
        return False
    return relative.name not in EXCLUDED_TOOL_FILES and not relative.name.startswith(
        "test_"
    )


def _should_prune_directory(relative: Path) -> bool:
    if relative.name in EXCLUDED_TREE_DIRS:
        return True
    if any(relative.parts[: len(prefix)] == prefix for prefix in EXCLUDED_PATH_PREFIXES):
        return True
    return len(relative.parts) == 2 and relative.parts[0] == "tools" and relative.parts[
        1
    ] in EXCLUDED_TOOL_DIRS


def _iter_worktree_files(repo_root: Path, roots: set[str]) -> Iterable[tuple[str, Path]]:
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        cwd=repo_root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    )
    if listed.returncode == 0:
        relative_paths = sorted(
            {
                Path(raw_path.decode("utf-8", errors="surrogateescape"))
                for raw_path in listed.stdout.split(b"\0")
                if raw_path
            },
            key=Path.as_posix,
        )
        for relative in relative_paths:
            if relative.is_absolute() or ".." in relative.parts:
                raise ValueError("Git worktree contains an unsafe path")
            path = repo_root / relative
            root_name = _owning_root(relative, roots)
            if (
                root_name is not None
                and path.is_file()
                and not path.is_symlink()
                and _is_scannable_path(relative, root_name)
            ):
                yield root_name, path
        return

    # Temporary checker fixtures are intentionally usable without initializing Git.
    if "." in roots:
        for path in sorted(repo_root.iterdir()):
            relative = path.relative_to(repo_root)
            if path.is_file() and _is_scannable_path(relative, "."):
                yield ".", path

    top_level_roots = sorted(
        {Path(root).parts[0] for root in roots if root != "." and Path(root).parts}
    )
    for top_level in top_level_roots:
        base = repo_root / top_level
        if not base.is_dir():
            continue
        for current, dirnames, filenames in os.walk(base):
            current_path = Path(current)
            dirnames[:] = sorted(
                name
                for name in dirnames
                if not _should_prune_directory(
                    (current_path / name).relative_to(repo_root)
                )
            )
            for filename in sorted(filenames):
                path = current_path / filename
                relative = path.relative_to(repo_root)
                root_name = _owning_root(relative, roots)
                if root_name is not None and _is_scannable_path(relative, root_name):
                    yield root_name, path


def _source_for_scan(relative: Path, text: str) -> str:
    if relative.suffix != ".rs":
        return text
    if relative == SCAFFOLD_TEMPLATE_PATH:
        if SCAFFOLD_RUST_MASKING != "cfg-test-items-only":
            raise ValueError(f"unsupported scaffold Rust masking policy: {SCAFFOLD_RUST_MASKING}")
        return mask_cfg_test_items(text)
    if DEFAULT_RUST_MASKING != "comments-literals-and-cfg-test-items":
        raise ValueError(f"unsupported default Rust masking policy: {DEFAULT_RUST_MASKING}")
    return mask_comments_literals_and_cfg_test_items(text)


def _merge_text_counts(
    counts: dict[tuple[str, str], SurfaceCount],
    *,
    root_name: str,
    relative: Path,
    text: str,
) -> None:
    if _is_explicitly_historical_text(relative, text):
        return
    rust_source = relative.suffix == ".rs"
    candidates = [
        (rule_name, rust_regex if rust_source else text_regex, hints)
        for rule_name, text_regex, rust_regex, hints in _COMPILED_RULES
        if any(hint in text for hint in hints)
    ]
    if not candidates:
        return
    search_text = _source_for_scan(relative, text)
    for rule_name, regex, hints in candidates:
        if not any(hint in search_text for hint in hints):
            continue
        matches = list(regex.finditer(search_text))
        if not matches:
            continue
        key = (root_name, rule_name)
        existing = counts.get(key)
        if existing is None:
            offset = matches[0].start()
            line_no = text.count("\n", 0, offset) + 1
            line_start = text.rfind("\n", 0, offset) + 1
            line_end = text.find("\n", offset)
            if line_end < 0:
                line_end = len(text)
            counts[key] = SurfaceCount(
                count=len(matches),
                path=relative,
                line_no=line_no,
                source=text[line_start:line_end].strip(),
            )
        else:
            counts[key] = SurfaceCount(
                count=existing.count + len(matches),
                path=existing.path,
                line_no=existing.line_no,
                source=existing.source,
            )


def _scanner_semantic_probe() -> dict[str, object]:
    roots = {".", "crates/demo", "docs", "tools"}
    path_cases = (
        Path("README.md"),
        Path("crates/demo/src/lib.rs"),
        Path("docs/archive/legacy.md"),
        Path("tools/test_generated.py"),
        Path("tools/check.rs"),
        Path("crates/demo/src/image.png"),
    )
    ownership_and_paths = [
        {
            "path": path.as_posix(),
            "owner": owner,
            "scannable": owner is not None and _is_scannable_path(path, owner),
        }
        for path in path_cases
        for owner in [_owning_root(path, roots)]
    ]

    counts: dict[tuple[str, str], SurfaceCount] = {}
    sources = (
        (
            "crates/demo",
            Path("crates/demo/src/lib.rs"),
            "// AppUi<'static, 'static>\n"
            "const LABEL: &str = \"Model<u8>\";\n"
            "#[cfg(test)] fn hidden(_: AppUi<'_, '_>) {}\n"
            "fn visible(_: AppUi<'_, '_>) {}\n",
        ),
        (
            "crates/demo",
            SCAFFOLD_TEMPLATE_PATH,
            "const TEMPLATE: &str = \"fn generated(_: Model<u8>) {}\";\n",
        ),
        (
            "docs",
            Path("docs/superseded.md"),
            "Status: Superseded\n\nAppUi<'static, 'static>\n",
        ),
        (
            "docs",
            Path("docs/current.md"),
            "AppUi<'static, 'static>\nAppUi<'static, 'static>\n",
        ),
    )
    scan_error = None
    for root_name, relative, text in sources:
        try:
            _merge_text_counts(
                counts,
                root_name=root_name,
                relative=relative,
                text=text,
            )
        except ValueError as error:
            scan_error = str(error)
            break
    observed_counts = [
        {
            "root": root_name,
            "rule": rule_name,
            "count": count.count,
            "path": count.path.as_posix(),
            "line": count.line_no,
        }
        for (root_name, rule_name), count in sorted(counts.items())
    ]
    return {
        "paths": ownership_and_paths,
        "counts": observed_counts,
        "error": scan_error,
    }


def scan_surface_counts(
    repo_root: Path,
    roots: set[str] | None = None,
) -> dict[tuple[str, str], SurfaceCount]:
    """Aggregate current legacy occurrences by owning root and rule."""

    scan_roots = required_roots_from_disposition(repo_root) if roots is None else roots
    counts: dict[tuple[str, str], SurfaceCount] = {}
    for root_name, path in _iter_worktree_files(repo_root, scan_roots):
        text = path.read_text(encoding="utf-8", errors="replace")
        _merge_text_counts(
            counts,
            root_name=root_name,
            relative=path.relative_to(repo_root),
            text=text,
        )
    return counts


def resolve_commit(repo_root: Path, git_ref: str) -> str:
    try:
        return resolve_snapshot_commit(repo_root, git_ref)
    except BaselineRefError as error:
        raise ValueError(
            f"Git ref does not resolve to a canonical commit: {git_ref}"
        ) from error


def _git_path_batches(
    paths: Sequence[Path], *, max_argument_bytes: int = 64 * 1024
) -> Iterable[list[Path]]:
    batch: list[Path] = []
    batch_bytes = 0
    for path in paths:
        argument_bytes = len(os.fsencode(path.as_posix())) + 1
        if batch and batch_bytes + argument_bytes > max_argument_bytes:
            yield batch
            batch = []
            batch_bytes = 0
        batch.append(path)
        batch_bytes += argument_bytes
    if batch:
        yield batch


def _tree_blobs_at_commit(
    repo_root: Path,
    commit: str,
    paths: Sequence[Path] | None = None,
) -> list[tuple[str, Path]]:
    blobs: list[tuple[str, Path]] = []
    batches: Iterable[Sequence[Path]] = (
        ((),) if paths is None else _git_path_batches(paths)
    )
    for batch in batches:
        command = ["git", "--literal-pathspecs", "ls-tree", "-r", "-z", commit]
        if paths is not None:
            command.extend(["--", *(path.as_posix() for path in batch)])
        listed = subprocess.run(
            command,
            cwd=repo_root,
            check=False,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        if listed.returncode != 0:
            raise ValueError(f"could not enumerate comparison commit {commit}")
        for record in listed.stdout.split(b"\0"):
            if not record:
                continue
            metadata, separator, raw_path = record.partition(b"\t")
            fields = metadata.split()
            if not separator or len(fields) != 3:
                raise ValueError(f"could not parse comparison tree entry in {commit}")
            mode, object_type, object_id = fields
            if mode == b"120000" or object_type != b"blob":
                continue
            relative = Path(raw_path.decode("utf-8", errors="surrogateescape"))
            if relative.is_absolute() or ".." in relative.parts:
                raise ValueError("comparison tree contains an unsafe path")
            blobs.append((object_id.decode("ascii"), relative))
    return blobs


def _read_git_blobs(
    repo_root: Path,
    selected: Sequence[tuple[str, Path, str]],
) -> Iterable[tuple[Path, str, str]]:
    if not selected:
        return
    request = b"".join(f"{object_id}\n".encode("ascii") for object_id, _, _ in selected)
    result = subprocess.run(
        ["git", "cat-file", "--batch"],
        cwd=repo_root,
        check=False,
        input=request,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if result.returncode != 0:
        error = result.stderr.decode("utf-8", errors="replace").strip()
        raise ValueError(f"Git blob reader failed: {error}")

    output = result.stdout
    cursor = 0
    for expected_id, relative, root_name in selected:
        header_end = output.find(b"\n", cursor)
        if header_end < 0:
            raise ValueError(f"comparison blob {relative.as_posix()} has no header")
        fields = output[cursor:header_end].decode(
            "ascii", errors="replace"
        ).split()
        if len(fields) != 3 or fields[:2] != [expected_id, "blob"]:
            raise ValueError(f"could not read comparison blob {relative.as_posix()}")
        size = int(fields[2])
        content_start = header_end + 1
        content_end = content_start + size
        if content_end >= len(output) or output[content_end : content_end + 1] != b"\n":
            raise ValueError(f"comparison blob {relative.as_posix()} was truncated")
        yield (
            relative,
            root_name,
            output[content_start:content_end].decode("utf-8", errors="replace"),
        )
        cursor = content_end + 1
    if cursor != len(output):
        raise ValueError("Git blob reader returned unexpected trailing data")


def _git_text_at_path(repo_root: Path, commit: str, relative: Path) -> str | None:
    result = subprocess.run(
        ["git", "cat-file", "-p", f"{commit}:{relative.as_posix()}"],
        cwd=repo_root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if result.returncode != 0:
        return None
    return result.stdout.decode("utf-8", errors="replace")


def _rule_contract_violations(
    repo_root: Path,
    compare_commit: str,
) -> list[LegacySurfaceViolation]:
    contract_path = repo_root / LEGACY_RULE_CONTRACT_PATH
    if not contract_path.is_file():
        return [
            LegacySurfaceViolation(
                rule="legacy-surface-rule-contract-missing",
                message="the checked-in legacy rule contract is required",
                path=contract_path,
            )
        ]

    current = _load_rule_contract(
        contract_path.read_text(encoding="utf-8"),
        source=LEGACY_RULE_CONTRACT_PATH.as_posix(),
    )
    expected_rules = legacy_rule_contract_entries()
    expected_scanner = legacy_scanner_contract_digest()
    if current.rules != expected_rules or current.scanner_digest != expected_scanner:
        changed = []
        if current.scanner_digest != expected_scanner:
            changed.append("scanner")
        changed.extend(sorted(set(current.rules) ^ set(expected_rules)))
        changed.extend(
            name
            for name in sorted(set(current.rules) & set(expected_rules))
            if current.rules[name] != expected_rules[name]
        )
        return [
            LegacySurfaceViolation(
                rule="legacy-surface-rule-contract-mismatch",
                message=(
                    "the scanner rules and checked-in rule contract differ: "
                    + ", ".join(dict.fromkeys(changed))
                ),
                path=contract_path,
            )
        ]

    baseline_text = _git_text_at_path(
        repo_root,
        compare_commit,
        LEGACY_RULE_CONTRACT_PATH,
    )
    if baseline_text is None:
        # One bootstrap commit may introduce the contract. Every later comparison is locked.
        return []
    baseline = _load_rule_contract(
        baseline_text,
        source=f"{compare_commit[:12]}:{LEGACY_RULE_CONTRACT_PATH}",
    )
    regressed = []
    if current.scanner_digest != baseline.scanner_digest:
        regressed.append("scanner")
    regressed.extend(
        sorted(
            name
            for name, digest in baseline.rules.items()
            if current.rules.get(name) != digest
        )
    )
    if not regressed:
        return []
    return [
        LegacySurfaceViolation(
            rule="legacy-surface-rule-contract-regressed",
            message=(
                "existing migration rules may not be removed or changed: "
                + ", ".join(regressed)
            ),
            path=contract_path,
        )
    ]


def scan_surface_counts_at_commit(
    repo_root: Path,
    git_ref: str,
    roots: set[str] | None = None,
) -> tuple[str, dict[tuple[str, str], SurfaceCount]]:
    """Run the current aggregate scanner against an immutable Git tree."""

    scan_roots = required_roots_from_disposition(repo_root) if roots is None else roots
    commit = resolve_commit(repo_root, git_ref)
    selected: list[tuple[str, Path, str]] = []
    for object_id, relative in _tree_blobs_at_commit(repo_root, commit):
        root_name = _owning_root(relative, scan_roots)
        if root_name is not None and _is_scannable_path(relative, root_name):
            selected.append((object_id, relative, root_name))
    selected.sort(key=lambda item: item[1].as_posix())

    counts: dict[tuple[str, str], SurfaceCount] = {}
    for relative, root_name, text in _read_git_blobs(repo_root, selected):
        _merge_text_counts(
            counts,
            root_name=root_name,
            relative=relative,
            text=text,
        )
    return commit, counts


def _changed_worktree_paths(repo_root: Path, commit: str) -> list[Path]:
    changed = subprocess.run(
        ["git", "diff", "--no-renames", "--name-only", "-z", commit, "--"],
        cwd=repo_root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if changed.returncode != 0:
        error = changed.stderr.decode("utf-8", errors="replace").strip()
        raise ValueError(f"could not compare the worktree with {commit}: {error}")
    untracked = subprocess.run(
        ["git", "ls-files", "-z", "--others", "--exclude-standard"],
        cwd=repo_root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if untracked.returncode != 0:
        error = untracked.stderr.decode("utf-8", errors="replace").strip()
        raise ValueError(f"could not enumerate untracked files: {error}")
    raw_paths = changed.stdout.split(b"\0") + untracked.stdout.split(b"\0")
    paths = {
        Path(raw_path.decode("utf-8", errors="surrogateescape"))
        for raw_path in raw_paths
        if raw_path
    }
    if any(path.is_absolute() or ".." in path.parts for path in paths):
        raise ValueError("Git comparison contains an unsafe path")
    return sorted(paths, key=Path.as_posix)


def _changed_surface_deltas(
    repo_root: Path,
    commit: str,
    roots: set[str],
) -> tuple[
    dict[tuple[str, str], int],
    dict[tuple[str, str], SurfaceCount],
]:
    changed_paths = _changed_worktree_paths(repo_root, commit)
    if not changed_paths:
        return {}, {}
    changed_set = set(changed_paths)
    baseline_files = [
        (object_id, relative, root_name)
        for object_id, relative in _tree_blobs_at_commit(
            repo_root, commit, changed_paths
        )
        if relative in changed_set
        if (root_name := _owning_root(relative, roots)) is not None
        if _is_scannable_path(relative, root_name)
    ]
    baseline_files.sort(key=lambda item: item[1].as_posix())

    deltas: dict[tuple[str, str], int] = {}
    for relative, root_name, text in _read_git_blobs(repo_root, baseline_files):
        file_counts: dict[tuple[str, str], SurfaceCount] = {}
        _merge_text_counts(
            file_counts,
            root_name=root_name,
            relative=relative,
            text=text,
        )
        for key, observation in file_counts.items():
            deltas[key] = deltas.get(key, 0) - observation.count

    current_samples: dict[tuple[str, str], SurfaceCount] = {}
    for relative in changed_paths:
        root_name = _owning_root(relative, roots)
        path = repo_root / relative
        if (
            root_name is None
            or not path.is_file()
            or path.is_symlink()
            or not _is_scannable_path(relative, root_name)
        ):
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        file_counts: dict[tuple[str, str], SurfaceCount] = {}
        _merge_text_counts(
            file_counts,
            root_name=root_name,
            relative=relative,
            text=text,
        )
        for key, observation in file_counts.items():
            deltas[key] = deltas.get(key, 0) + observation.count
            current_samples.setdefault(key, observation)
    return deltas, current_samples


def _growth_violations(
    repo_root: Path,
    compare_commit: str,
    baseline: Mapping[tuple[str, str], SurfaceCount],
    current: Mapping[tuple[str, str], SurfaceCount],
    changed_samples: Mapping[tuple[str, str], SurfaceCount],
) -> list[LegacySurfaceViolation]:
    violations: list[LegacySurfaceViolation] = []
    for key in sorted(set(baseline) | set(current)):
        baseline_count = baseline[key].count if key in baseline else 0
        current_count = current[key].count if key in current else 0
        if current_count <= baseline_count:
            continue
        root_name, legacy_rule = key
        sample = changed_samples.get(key, current[key])
        violations.append(
            LegacySurfaceViolation(
                rule="legacy-surface-growth",
                message=(
                    f"legacy surface {legacy_rule!r} in root {root_name!r} grew from "
                    f"{baseline_count} at {compare_commit[:12]} to {current_count} "
                    f"(+{current_count - baseline_count}); aggregate debt may only shrink"
                ),
                path=repo_root / sample.path,
                line_no=sample.line_no,
                source=sample.source,
            )
        )
    return violations


def compare_surface_counts(
    repo_root: Path,
    compare_ref: str,
) -> list[LegacySurfaceViolation]:
    """Reject growth in any ``(package/root, legacy rule)`` aggregate."""

    compare_commit = resolve_commit(repo_root, compare_ref)
    contract_violations = _rule_contract_violations(repo_root, compare_commit)
    if contract_violations:
        return contract_violations
    roots = required_roots_from_disposition(repo_root)
    deltas, changed_samples = _changed_surface_deltas(repo_root, compare_commit, roots)
    if not any(delta > 0 for delta in deltas.values()):
        return []

    # The diff proves whether growth occurred. Full counts are computed only for a
    # failing diagnostic, keeping the normal gate proportional to the changed tree.
    compare_commit, baseline = scan_surface_counts_at_commit(
        repo_root, compare_commit, roots
    )
    current = scan_surface_counts(repo_root, roots)
    return _growth_violations(
        repo_root,
        compare_commit,
        baseline,
        current,
        changed_samples,
    )
