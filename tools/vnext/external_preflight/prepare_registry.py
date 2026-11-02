#!/usr/bin/env python3
"""Stage unchanged Fret archives and a checksum-verified, locked crates.io mirror."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import sys
import tarfile
import time
import tomllib
import urllib.error
import urllib.request


CRATES_IO_INDEX = "https://github.com/rust-lang/crates.io-index"
CRATES_IO_SOURCE = f"registry+{CRATES_IO_INDEX}"
DEPENDENCY_FIELDS = {
    "version", "package", "features", "optional", "default-features", "registry-index"
}


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def index_path(name: str) -> Path:
    if not re.fullmatch(r"[A-Za-z0-9_-]+", name):
        raise ValueError(f"invalid Cargo package name: {name!r}")
    name = name.lower()
    if len(name) <= 2:
        return Path(str(len(name))) / name
    if len(name) == 3:
        return Path("3") / name[0] / name
    return Path(name[:2]) / name[2:4] / name


def read_index_document(request: urllib.request.Request) -> bytes:
    for attempt in range(3):
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                return response.read()
        except (TimeoutError, urllib.error.URLError) as error:
            reason = error.reason if isinstance(error, urllib.error.URLError) else error
            if not isinstance(reason, TimeoutError) or attempt == 2:
                raise
            delay = 1 << attempt
            print(
                f"index timeout; attempt {attempt + 2}/3 after {delay}s: {request.full_url}",
                file=sys.stderr,
            )
            time.sleep(delay)
    raise AssertionError("bounded index fetch exhausted without returning or raising")


def fret_entry(archive: Path) -> dict:
    """Map Cargo's normalized manifest to index data without resolving dependencies."""
    with tarfile.open(archive, "r:gz") as package:
        manifests = [
            member for member in package.getmembers()
            if len(Path(member.name).parts) == 2
            and Path(member.name).name == "Cargo.toml"
            and member.isfile()
        ]
        if len(manifests) != 1:
            raise ValueError(f"expected one normalized Cargo.toml in {archive}")
        with package.extractfile(manifests[0]) as stream:
            manifest = tomllib.loads(stream.read().decode())
    if {"patch", "replace", "workspace"} & manifest.keys():
        raise ValueError(f"archive manifest is not normalized: {archive}")
    package = manifest["package"]
    name, version = package["name"], package["version"]
    if not (name == "fret" or name.startswith("fret-")):
        raise ValueError(f"only explicit Fret archives may supply new index entries: {name}")
    index_path(name)
    if not isinstance(version, str) or "/" in version or "\\" in version:
        raise ValueError(f"invalid normalized package version in {archive}")
    if manifests[0].name != f"{name}-{version}/Cargo.toml":
        raise ValueError(f"archive root does not match package identity: {archive}")
    if package.get("publish") is False or package.get("publish") == []:
        raise ValueError(f"unpublishable package: {name}")
    dependencies = []
    tables = [(None, manifest)] + list(manifest.get("target", {}).items())
    for target, table in tables:
        for kind, key in (
            ("normal", "dependencies"), ("dev", "dev-dependencies"),
            ("build", "build-dependencies"),
        ):
            for alias, dependency in table.get(key, {}).items():
                if not isinstance(dependency, dict) or "version" not in dependency:
                    raise ValueError(f"dependency is not normalized/versioned: {name}:{alias}")
                unknown = dependency.keys() - DEPENDENCY_FIELDS
                if unknown:
                    raise ValueError(f"unsupported dependency fields: {name}:{alias}: {sorted(unknown)}")
                registry = dependency.get("registry-index")
                if registry not in (None, CRATES_IO_INDEX):
                    raise ValueError(f"non-crates.io dependency: {name}:{alias}")
                dependencies.append({
                    "name": alias,
                    "package": dependency.get("package"),
                    "req": dependency["version"],
                    "features": dependency.get("features", []),
                    "optional": dependency.get("optional", False),
                    "default_features": dependency.get("default-features", True),
                    "target": target,
                    "kind": kind,
                    "registry": None,
                })
    return {
        "name": name, "vers": version, "deps": dependencies,
        "cksum": digest(archive.read_bytes()),
        "features": {}, "features2": manifest.get("features", {}), "v": 2,
        "yanked": False, "links": package.get("links"),
        "rust_version": package.get("rust-version"),
    }


def prepare_registry(
    lockfile: Path, archives: list[Path], registry_cache: Path,
    output: Path, replay_from: Path | None = None,
) -> dict:
    lock_bytes = lockfile.read_bytes()
    locked = tomllib.loads(lock_bytes.decode())["package"]
    input_receipt_bytes = None
    input_receipt = None
    if replay_from is not None:
        input_receipt_bytes = (replay_from / "provenance" / "receipt.json").read_bytes()
        input_receipt = json.loads(input_receipt_bytes)
    supplied = {}
    lock_roots = []
    for archive in archives:
        entry = fret_entry(archive)
        identity = entry["name"], entry["vers"]
        if identity in supplied:
            raise ValueError(f"duplicate Fret archive: {identity}")
        supplied[identity] = archive, entry
        with tarfile.open(archive, "r:gz") as package:
            with package.extractfile(f"{identity[0]}-{identity[1]}/Cargo.lock") as stream:
                if stream.read() == lock_bytes:
                    lock_roots.append(identity)
    if not lock_roots:
        raise ValueError("input lockfile must exactly match a supplied archive's Cargo.lock")
    identities = {(item["name"], item["version"]) for item in locked}
    if not supplied.keys() <= identities:
        raise ValueError("every Fret archive must occur in the Cargo-generated lockfile")
    if len(identities) != len(locked):
        raise ValueError("multiple sources for the same package identity are unsupported")
    output.mkdir(parents=True, exist_ok=False)
    upstream = output / "provenance" / "crates-io-index"
    upstream.mkdir(parents=True)
    records, index_lines, original_indexes = [], {}, {}
    for item in locked:
        name, version = item["name"], item["version"]
        relative = index_path(name)
        if "/" in version or "\\" in version:
            raise ValueError(f"invalid locked version: {name} {version}")
        source = item.get("source")
        if source not in (None, CRATES_IO_SOURCE):
            raise ValueError(f"unsupported locked source: {name} {version}: {source}")
        if (name, version) in supplied:
            archive, entry = supplied[name, version]
            checksum = entry["cksum"]
            if item.get("checksum", checksum) != checksum:
                raise ValueError(f"locked Fret archive checksum mismatch: {name} {version}")
            line = json.dumps(entry, separators=(",", ":")).encode()
            origin = "supplied-fret-archive"
        else:
            if source != CRATES_IO_SOURCE or "checksum" not in item:
                raise ValueError(f"missing explicit Fret archive for local package: {name} {version}")
            archive = registry_cache / f"{name}-{version}.crate"
            checksum = digest(archive.read_bytes())
            if checksum != item["checksum"]:
                raise ValueError(f"locked crates.io archive checksum mismatch: {name} {version}")
            if relative not in original_indexes:
                if replay_from is None:
                    url = f"https://index.crates.io/{relative.as_posix()}"
                    request = urllib.request.Request(url, headers={"User-Agent": "fret-package-preflight"})
                    data = read_index_document(request)
                else:
                    data = (replay_from / "provenance" / "crates-io-index" / relative).read_bytes()
                    if digest(data) != input_receipt["upstream_index_sha256"][relative.as_posix()]:
                        raise ValueError(f"retained crates.io index snapshot checksum mismatch: {name}")
                original_indexes[relative] = data
                destination = upstream / relative
                destination.parent.mkdir(parents=True, exist_ok=True)
                destination.write_bytes(data)
            matching = []
            for candidate in original_indexes[relative].splitlines():
                value = json.loads(candidate)
                if value["name"] == name and value["vers"] == version:
                    matching.append((candidate, value))
            if len(matching) != 1:
                raise ValueError(f"expected one upstream index entry: {name} {version}")
            line, entry = matching[0]
            if entry["cksum"] != checksum:
                raise ValueError(f"crates.io index checksum mismatch: {name} {version}")
            origin = "crates.io"
        destination = output / f"{name}-{version}.crate"
        shutil.copyfile(archive, destination)
        if digest(destination.read_bytes()) != checksum:
            raise ValueError(f"copied archive checksum mismatch: {name} {version}")
        index_lines.setdefault(relative, []).append(line)
        records.append({
            "name": name, "version": version, "origin": origin,
            "archive_sha256": checksum, "index_entry_sha256": digest(line),
            "index_path": relative.as_posix(),
        })
    for relative, lines in index_lines.items():
        destination = output / "index" / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(b"\n".join(lines) + b"\n")
    (output / "provenance" / "Cargo.lock").write_bytes(lock_bytes)
    receipt = {
        "scope": "locked archive transport only; no release-root or journey admission",
        "lockfile_sha256": digest(lock_bytes),
        "lockfile_archive_roots": lock_roots,
        "crates_io_index_source": "https://index.crates.io/" if replay_from is None else "retained plain index snapshot",
        "input_receipt_sha256": digest(input_receipt_bytes) if input_receipt_bytes is not None else None,
        "packages": records,
        "upstream_index_sha256": {
            path.as_posix(): digest(data) for path, data in original_indexes.items()
        },
    }
    (output / "provenance" / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    return receipt


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lockfile", type=Path, required=True)
    parser.add_argument("--fret-archive", type=Path, action="append", required=True)
    parser.add_argument("--registry-cache", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True, help="new local-registry directory")
    parser.add_argument("--replay-from", type=Path, help="replay a prepared registry's upstream index, checked against its receipt")
    args = parser.parse_args()
    try:
        receipt = prepare_registry(
            args.lockfile, args.fret_archive, args.registry_cache,
            args.output, args.replay_from,
        )
    except (OSError, ValueError, KeyError, tarfile.TarError) as error:
        print(f"package registry preparation failed: {error}", file=sys.stderr)
        return 1
    print(f"prepared {len(receipt['packages'])} locked archives in {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
