#!/usr/bin/env python3

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parent.parent
FIXTURE_ROOT = REPO_ROOT / "tools" / "fixtures" / "vnext-facade-authoring"
MANIFEST = FIXTURE_ROOT / "Cargo.toml"
FRET_MANIFEST = (REPO_ROOT / "ecosystem" / "fret" / "Cargo.toml").resolve()


def run_cargo(*args: str, target_dir: Path) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(target_dir)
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


def main() -> None:
    with tempfile.TemporaryDirectory(prefix="fret-vnext-facade-authoring-") as tmp:
        target_dir = Path(tmp)
        metadata = run_cargo(
            "metadata",
            "--offline",
            "--format-version=1",
            target_dir=target_dir,
        )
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

        check = run_cargo("check", "--offline", target_dir=target_dir)
        if check.returncode != 0:
            fail("facade-only downstream authoring contract failed", check)

    print("vNext facade-only downstream authoring contract passed")


if __name__ == "__main__":
    main()
