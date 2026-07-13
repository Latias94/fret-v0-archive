"""Environment collection and qualification for live-code measurements."""

from __future__ import annotations

import hashlib
import os
import platform
import shutil
import subprocess
from pathlib import Path
from typing import Any, Sequence

from .artifacts import hash_evidence_files
from .protocol import PROBE_VERSION


def command_output(command: Sequence[str], root: Path) -> str:
    result = subprocess.run(
        command,
        cwd=root,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    return result.stdout.strip()


def collect_environment(
    root: Path,
    source_path: Path,
    command: Sequence[str],
    poll_ms: int,
    profile: str,
    evidence_paths: Sequence[Path],
) -> dict[str, Any]:
    rustc_verbose = command_output(["rustc", "-vV"], root)
    host = next(
        (
            line.split(":", 1)[1].strip()
            for line in rustc_verbose.splitlines()
            if line.startswith("host:")
        ),
        "unknown",
    )
    memory_bytes: int | None = None
    if shutil.which("sysctl"):
        raw_memory = command_output(["sysctl", "-n", "hw.memsize"], root)
        if raw_memory.isdigit():
            memory_bytes = int(raw_memory)
    cpu = platform.processor() or command_output(["uname", "-m"], root)
    if shutil.which("sysctl"):
        cpu = command_output(["sysctl", "-n", "machdep.cpu.brand_string"], root) or cpu
    git_status = command_output(["git", "status", "--porcelain=v1", "-z"], root)
    git_dirty = bool(git_status)
    staged_diff = subprocess.run(
        ["git", "diff", "--cached", "--binary", "--no-ext-diff"],
        cwd=root,
        check=True,
        stdout=subprocess.PIPE,
    ).stdout
    worktree_diff = subprocess.run(
        ["git", "diff", "--binary", "--no-ext-diff"],
        cwd=root,
        check=True,
        stdout=subprocess.PIPE,
    ).stdout
    return {
        "git_sha": command_output(["git", "rev-parse", "HEAD"], root),
        "git_dirty": git_dirty,
        "git_status_sha256": hashlib.sha256(git_status.encode()).hexdigest(),
        "git_staged_diff_sha256": hashlib.sha256(staged_diff).hexdigest(),
        "git_worktree_diff_sha256": hashlib.sha256(worktree_diff).hexdigest(),
        "evidence_file_sha256": hash_evidence_files(root, evidence_paths),
        "os": platform.platform(),
        "arch": platform.machine(),
        "target_triple": host,
        "cpu": cpu,
        "memory_bytes": memory_bytes,
        "rustc_version": rustc_verbose,
        "cargo_version": command_output(["cargo", "--version"], root),
        "linker": command_output(["cc", "--version"], root).splitlines()[0]
        if shutil.which("cc")
        else "unknown",
        "profile": profile,
        "power_mode": command_output(["pmset", "-g", "ps"], root)
        if shutil.which("pmset")
        else "unsupported",
        "display_state": command_output(
            ["system_profiler", "SPDisplaysDataType"], root
        )
        if shutil.which("system_profiler")
        else "unsupported",
        "display_assertions": command_output(["pmset", "-g", "assertions"], root)
        if shutil.which("pmset")
        else "unsupported",
        "build_environment": {
            name: os.environ.get(name)
            for name in (
                "CC",
                "CFLAGS",
                "CARGO_BUILD_RUSTFLAGS",
                "CARGO_ENCODED_RUSTFLAGS",
                "RUSTC",
                "RUSTC_WRAPPER",
                "RUSTFLAGS",
            )
        },
        "probe_version": PROBE_VERSION,
        "corpus_source_sha256": hashlib.sha256(source_path.read_bytes()).hexdigest(),
        "public_watch_command": list(command),
        "poll_interval_ms": poll_ms,
    }


def environment_blockers(environment: dict[str, Any]) -> list[str]:
    blockers: list[str] = []
    if environment.get("git_dirty") is True:
        blockers.append("dirty-worktree")
    if "apple-darwin" in str(environment.get("target_triple", "")):
        display_state = str(environment.get("display_state", ""))
        if not display_state or display_state == "unsupported":
            blockers.append("display-state-unavailable")
        else:
            display_records = macos_display_records(display_state)
            online_displays = [
                record for record in display_records if record.get("Online") == "Yes"
            ]
            if not online_displays:
                blockers.append("display-not-online")
            elif any(
                record.get("Display Asleep") == "No" for record in online_displays
            ):
                pass
            elif any(
                record.get("Display Asleep") == "Yes" for record in online_displays
            ):
                blockers.append("display-asleep")
            elif macos_user_activity_indicates_awake(
                str(environment.get("display_assertions", ""))
            ):
                pass
            else:
                blockers.append("display-awake-state-unavailable")
    power_mode = str(environment.get("power_mode", ""))
    if not power_mode or power_mode in {"unknown", "unsupported"}:
        blockers.append("power-mode-unavailable")
    return blockers


def macos_display_records(display_state: str) -> list[dict[str, str]]:
    """Extract the minimal per-display state required for a native frame campaign.

    ``system_profiler SPDisplaysDataType`` is human-readable rather than a stable machine API.
    The parser intentionally recognizes only the `Displays:` section and its empty-value display
    headings, then preserves the three fields needed by the qualification contract. Unknown
    output consequently yields no qualified display and fails closed.
    """

    records: list[dict[str, str]] = []
    current: dict[str, str] | None = None
    in_displays_section = False
    for raw_line in display_state.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        if line == "Displays:":
            in_displays_section = True
            continue
        if not in_displays_section or ":" not in line:
            continue
        key, value = (part.strip() for part in line.split(":", 1))
        if not value:
            if current is not None:
                records.append(current)
            current = {"name": key}
            continue
        if current is not None and key in {"Online", "Display Asleep", "Main Display"}:
            current[key] = value
    if current is not None:
        records.append(current)
    return records


def macos_user_activity_indicates_awake(display_assertions: str) -> bool:
    """Use the current macOS user-activity power assertion as a fallback signal.

    Recent macOS releases can omit ``Display Asleep`` from ``system_profiler`` even for an
    active display. The raw assertion output remains in the environment fingerprint, and the
    campaign still requires an actual committed-frame receipt, so this only prevents a missing
    presentation field from making a valid campaign impossible to start.
    """

    return any(
        line.split() == ["UserIsActive", "1"]
        for line in display_assertions.splitlines()
    )
