#!/usr/bin/env python3
"""Compile the standalone UI-free docking profile and reject its legacy import."""

from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys


ROOT = Path(__file__).resolve().parent.parent
FIXTURE = ROOT / "tools" / "fixtures" / "vnext-docking-contract"


def cargo(*arguments: str) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env.setdefault("CARGO_TARGET_DIR", str(ROOT / "target"))
    env["CARGO_BUILD_JOBS"] = "1"
    env["CARGO_INCREMENTAL"] = "0"
    env["CARGO_TERM_COLOR"] = "never"
    return subprocess.run(
        ["cargo", *arguments, "--locked", "--offline"], cwd=FIXTURE,
        env=env, text=True, capture_output=True, check=False,
    )


def main() -> int:
    metadata = cargo("metadata", "--format-version=1")
    if metadata.returncode:
        print(metadata.stderr, file=sys.stderr)
        return metadata.returncode
    data = json.loads(metadata.stdout)
    packages = {item["id"]: item["name"] for item in data["packages"]}
    nodes = data["resolve"]["nodes"]
    forbidden = {
        "fret-ui", "fret-ui-kit", "fret-authoring", "fret-dnd", "fret-ui-headless",
        "fret-window-style-profiles", "fret-app", "fret-bootstrap", "fret-framework",
        "fret-launch", "wgpu", "winit", "web-sys", "naga", "subsecond", "subsecond-types",
    }
    resolved = {packages[node["id"]] for node in nodes}
    unexpected = resolved & forbidden | {
        name for name in resolved if name.startswith((
            "fret-ui-", "fret-render", "fret-host-", "fret-runner", "fret-platform-",
            "fret-live-", "wgpu-",
        ))
    }
    if unexpected:
        raise RuntimeError(f"contract consumer resolved forbidden dependencies: {sorted(unexpected)}")
    docking = next(node for node in nodes if packages[node["id"]] == "fret-docking")
    if set(docking["features"]) != {"extension-contract"}:
        raise RuntimeError(f"unexpected docking feature unification: {docking['features']}")
    runtime = next(node for node in nodes if packages[node["id"]] == "fret-runtime")
    if "legacy-model" in runtime["features"]:
        raise RuntimeError("contract consumer enabled the temporary Model owner")
    positive = cargo("run", "--bin", "contract")
    if positive.returncode:
        print(positive.stderr, file=sys.stderr)
        return positive.returncode
    for binary, symbols in (
        ("legacy_import", ("fret_docking::DockSurface",)),
        ("model_import", ("fret_runtime::Model", "fret_runtime::WeakModel", "fret_runtime::model")),
    ):
        negative = cargo("check", "--bin", binary, "--message-format=json")
        diagnostics = []
        for line in negative.stdout.splitlines():
            message = json.loads(line)
            if message.get("reason") == "compiler-message":
                diagnostic = message["message"]
                if (diagnostic.get("code") or {}).get("code") == "E0432":
                    diagnostics.append(diagnostic["message"])
        missing = [symbol for symbol in symbols if not any(symbol in item for item in diagnostics)]
        if negative.returncode == 0 or missing:
            print(negative.stdout, file=sys.stderr)
            print(negative.stderr, file=sys.stderr)
            raise RuntimeError(f"contract-only consumer did not reject {symbols}")
    print(f"UI-free contract: {len(resolved)} resolved packages; provider executes; DockSurface, Model and WeakModel imports rejected (E0432)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
