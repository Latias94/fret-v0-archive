#!/usr/bin/env python3

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path


METADATA_PATH = Path(".agents/skills/metadata.json")
VERSION_PATTERN = re.compile(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)")


def parse_version(value: object) -> tuple[tuple[int, int, int], str]:
    if not isinstance(value, str):
        raise ValueError("skills metadata version must be a string")
    match = VERSION_PATTERN.fullmatch(value)
    if match is None:
        raise ValueError(f"invalid skills release version: {value!r}")
    parts = tuple(int(part) for part in match.groups())
    return parts, ".".join(str(part) for part in parts)


def release_outputs(new_version: object, old_version: object | None) -> dict[str, str]:
    new_release, canonical_version = parse_version(new_version)
    if old_version is not None:
        old_release, _ = parse_version(old_version)
        if new_release < old_release:
            raise ValueError(
                f"skills release version must not decrease: "
                f"{old_version} -> {canonical_version}"
            )
        if new_release == old_release:
            return {"bumped": "false"}

    return {
        "bumped": "true",
        "new_version": canonical_version,
        "tag": f"fret-skills-v{canonical_version}",
    }


def read_version(text: str) -> str:
    metadata = json.loads(text)
    if not isinstance(metadata, dict) or "version" not in metadata:
        raise ValueError("skills metadata must contain a version field")
    version = metadata["version"]
    if not isinstance(version, str):
        raise ValueError("skills metadata version must be a string")
    return version


def previous_version(before: str) -> str | None:
    if not before or set(before) == {"0"}:
        return None
    subprocess.run(
        ["git", "cat-file", "-e", f"{before}^{{commit}}"],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    revision = f"{before}:{METADATA_PATH.as_posix()}"
    exists = subprocess.run(
        ["git", "cat-file", "-e", revision],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=False,
    )
    if exists.returncode != 0:
        return None
    previous = subprocess.run(
        ["git", "show", revision],
        check=True,
        capture_output=True,
        text=True,
    )
    return read_version(previous.stdout)


def main() -> int:
    if len(sys.argv) != 3:
        raise SystemExit("usage: skills_release_version.py <before-sha> <github-output>")
    before, output_path = sys.argv[1:]
    current = read_version(METADATA_PATH.read_text(encoding="utf-8"))
    outputs = release_outputs(current, previous_version(before))
    with Path(output_path).open("a", encoding="utf-8") as output:
        for name, value in outputs.items():
            output.write(f"{name}={value}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
