#!/usr/bin/env python3

from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parent.parent
FIXTURE_ROOT = REPO_ROOT / "tools" / "fixtures" / "vnext-facade-authoring"
MANIFEST = FIXTURE_ROOT / "Cargo.toml"
FRET_MANIFEST = (REPO_ROOT / "ecosystem" / "fret" / "Cargo.toml").resolve()
ROOT_LEAK_CASE = (FIXTURE_ROOT / "cases" / "root_leaks.rs").resolve()
FORBIDDEN_IMPORTS = (
    "fret::Element",
    "fret::WeakEntity",
    "fret::WindowUiRuntime",
    "fret::authoring::ElementContext",
    "fret::sources::SourceActivation",
    "fret::sources::SourceDescriptor",
    "fret::sources::SourceReceiver",
    "fret::sources::SubscriptionIngress",
    "fret::sources::SubscriptionTicket",
)


def run_cargo(*args: str) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env.setdefault("CARGO_TARGET_DIR", str(REPO_ROOT / "target"))
    env["CARGO_TERM_COLOR"] = "never"
    return subprocess.run(
        ["cargo", *args, "--locked", "--manifest-path", str(MANIFEST)],
        cwd=FIXTURE_ROOT,
        env=env,
        check=False,
        capture_output=True,
        text=True,
    )


def fail(message: str, result: subprocess.CompletedProcess[str] | None = None) -> None:
    print(f"error: {message}", file=sys.stderr)
    if result is not None:
        if result.stdout:
            print(result.stdout, file=sys.stderr)
        if result.stderr:
            print(result.stderr, file=sys.stderr)
    raise SystemExit(1)


def unresolved_import_messages(result: subprocess.CompletedProcess[str]) -> str:
    messages = []
    for line in result.stdout.splitlines():
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if message.get("reason") != "compiler-message":
            continue
        diagnostic = message.get("message")
        if not isinstance(diagnostic, dict):
            continue
        if (diagnostic.get("code") or {}).get("code") != "E0432":
            continue
        spans = diagnostic.get("spans", [])
        if any(
            span.get("is_primary")
            and (FIXTURE_ROOT / span["file_name"]).resolve() == ROOT_LEAK_CASE
            for span in spans
            if isinstance(span, dict) and isinstance(span.get("file_name"), str)
        ):
            messages.append(str(diagnostic.get("message", "")))
    return "\n".join(messages)


def main() -> None:
    metadata = run_cargo("metadata", "--offline", "--format-version=1")
    if metadata.returncode != 0:
        fail("facade fixture metadata failed", metadata)

    payload = json.loads(metadata.stdout)
    fixture = next(
        (
            package
            for package in payload["packages"]
            if Path(package["manifest_path"]).resolve() == MANIFEST.resolve()
        ),
        None,
    )
    if fixture is None:
        fail("facade fixture package is missing from cargo metadata")

    direct_dependencies = fixture["dependencies"]
    if len(direct_dependencies) != 1:
        fail(
            "facade fixture must depend directly on exactly `fret`; "
            f"found {[dependency['name'] for dependency in direct_dependencies]}"
        )
    fret_dependency = direct_dependencies[0]
    dependency_path = Path(fret_dependency["path"]) / "Cargo.toml"
    if (
        fret_dependency["name"] != "fret"
        or fret_dependency["kind"] is not None
        or dependency_path.resolve() != FRET_MANIFEST
        or fret_dependency["uses_default_features"]
        or fret_dependency["features"]
    ):
        fail(
            "facade fixture dependency must be the local `fret` package with "
            "default features disabled and no explicit features"
        )

    check = run_cargo("check", "--offline")
    if check.returncode != 0:
        fail("facade-only downstream authoring contract failed", check)

    root_leaks = run_cargo(
        "check",
        "--offline",
        "--message-format=json",
        "--features",
        "case-root-leaks",
        "--bin",
        "root_leaks",
    )
    if root_leaks.returncode == 0:
        fail("advanced integration names leaked from the ordinary facade", root_leaks)
    diagnostics = unresolved_import_messages(root_leaks)
    missing = [path for path in FORBIDDEN_IMPORTS if f"`{path}`" not in diagnostics]
    if missing:
        fail(
            "facade leak fixture did not reject every advanced integration name; "
            f"missing diagnostics for {missing}",
            root_leaks,
        )

    print("vNext facade-only downstream authoring contract passed")


if __name__ == "__main__":
    main()
