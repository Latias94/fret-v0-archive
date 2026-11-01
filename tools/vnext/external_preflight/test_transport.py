#!/usr/bin/env python3
"""Exercise one support-package registry and isolated Cargo rejection controls."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib


REPO_ROOT = Path(__file__).resolve().parents[3]
FIXTURE = REPO_ROOT / "tools" / "fixtures" / "vnext-registry-transport"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--registry", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True, help="new evidence directory outside the checkout")
    parser.add_argument("--target-dir", type=Path, default=REPO_ROOT / "target")
    parser.add_argument("--macos-sandbox-profile", type=Path, help="optional sandbox-exec policy applied to every Cargo process")
    args = parser.parse_args()
    output = args.output.resolve()
    if output.is_relative_to(REPO_ROOT):
        parser.error("the consumer evidence directory must be outside the checkout")
    if args.macos_sandbox_profile and sys.platform != "darwin":
        parser.error("--macos-sandbox-profile requires macOS")
    output.mkdir(parents=True, exist_ok=False)
    registry = args.registry.resolve()
    receipt_bytes = (registry / "provenance" / "receipt.json").read_bytes()
    receipt = json.loads(receipt_bytes)
    core = next(item for item in receipt["packages"] if item["name"] == "fret-core")
    third_party = next(item for item in receipt["packages"] if item["name"] == "serde")
    if core["version"] != "0.1.0":
        parser.error("this frozen support-package control requires fret-core 0.1.0")
    prefix = []
    if args.macos_sandbox_profile:
        prefix = ["sandbox-exec", "-f", str(args.macos_sandbox_profile.resolve())]
    results = []

    def verify_registry(mirror: Path) -> None:
        for item in receipt["packages"]:
            archive = mirror / f"{item['name']}-{item['version']}.crate"
            if hashlib.sha256(archive.read_bytes()).hexdigest() != item["archive_sha256"]:
                raise RuntimeError(f"registry archive differs from preparation receipt: {archive.name}")
            matches = []
            for line in (mirror / "index" / item["index_path"]).read_bytes().splitlines():
                value = json.loads(line)
                if (value["name"], value["vers"]) == (item["name"], item["version"]):
                    matches.append(line)
            if len(matches) != 1 or hashlib.sha256(matches[0]).hexdigest() != item["index_entry_sha256"]:
                raise RuntimeError(f"registry index differs from preparation receipt: {item['name']}")

    def run(label: str, cargo_args: list[str], consumer: Path, cargo_home: Path) -> subprocess.CompletedProcess:
        env = os.environ.copy()
        env.update(
            CARGO_HOME=str(cargo_home), CARGO_TARGET_DIR=str(args.target_dir.resolve()),
            CARGO_BUILD_JOBS="1", CARGO_INCREMENTAL="0", CARGO_TERM_COLOR="never",
            RUSTUP_TOOLCHAIN="1.92.0",
        )
        inherited = [key for key in env if key.startswith("CARGO_") and key not in (
            "CARGO_HOME", "CARGO_TARGET_DIR", "CARGO_BUILD_JOBS", "CARGO_INCREMENTAL", "CARGO_TERM_COLOR",
        )]
        for key in inherited:
            del env[key]
        compiler_overrides = [key for key in (
            "RUSTC", "RUSTDOC", "RUSTFLAGS", "RUSTDOCFLAGS", "RUSTC_WRAPPER",
            "RUSTC_WORKSPACE_WRAPPER", "RUSTC_BOOTSTRAP",
        ) if key in env]
        for key in compiler_overrides:
            del env[key]
        env.update(RUSTC_WRAPPER="", RUSTC_WORKSPACE_WRAPPER="")
        command = prefix + ["cargo", *cargo_args]
        record = {
            "label": label, "argv": command, "cwd": str(consumer),
            "started_utc": datetime.now(timezone.utc).isoformat(),
            "env_overrides": {key: env[key] for key in (
                "CARGO_HOME", "CARGO_TARGET_DIR", "CARGO_BUILD_JOBS", "CARGO_INCREMENTAL", "RUSTUP_TOOLCHAIN",
                "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
            )},
            "removed_inherited_cargo_variables": inherited,
            "removed_inherited_compiler_variables": compiler_overrides,
        }
        proc = subprocess.run(command, cwd=consumer, env=env, capture_output=True, text=True, timeout=180)
        (output / f"{label}.stdout").write_text(proc.stdout)
        (output / f"{label}.stderr").write_text(proc.stderr)
        record.update(exit_code=proc.returncode, ended_utc=datetime.now(timezone.utc).isoformat())
        (output / f"{label}.json").write_text(json.dumps(record, indent=2) + "\n")
        return proc

    cases = (
        "control", "missing-fret-archive", "corrupt-fret-archive",
        "corrupt-third-party-archive", "missing-fret-index", "corrupt-fret-index",
    )
    for case in cases:
        case_root = output / case
        mirror = case_root / "registry"
        shutil.copytree(registry, mirror)
        verify_registry(mirror)
        consumer = case_root / "consumer"
        shutil.copytree(FIXTURE, consumer)
        config = consumer / ".cargo" / "config.toml"
        config.parent.mkdir()
        config.write_text(
            '[source.crates-io]\nreplace-with = "fret-preflight"\n\n'
            '[source.fret-preflight]\nlocal-registry = ' + json.dumps(str(mirror)) + "\n"
        )
        for ancestor in consumer.parents:
            if any((ancestor / ".cargo" / name).exists() for name in ("config", "config.toml")):
                raise RuntimeError(f"unexpected inherited Cargo configuration in {ancestor}")
        cargo_home = case_root / "cargo-home"
        cargo_home.mkdir()
        core_archive = mirror / f"fret-core-{core['version']}.crate"
        core_index = mirror / "index" / "fr" / "et" / "fret-core"
        if case == "missing-fret-archive":
            core_archive.unlink()
        elif case in ("corrupt-fret-archive", "corrupt-third-party-archive"):
            selected = core_archive if case == "corrupt-fret-archive" else mirror / f"{third_party['name']}-{third_party['version']}.crate"
            data = bytearray(selected.read_bytes())
            data[-1] ^= 1
            selected.write_bytes(data)
        elif case == "missing-fret-index":
            core_index.unlink()
        elif case == "corrupt-fret-index":
            entry = json.loads(core_index.read_text())
            entry["cksum"] = "0" * 64
            core_index.write_text(json.dumps(entry) + "\n")
        metadata = run(f"{case}-metadata", ["metadata", "--offline", "--format-version=1"], consumer, cargo_home)
        if case == "control":
            if metadata.returncode != 0:
                raise RuntimeError("control metadata failed; inspect the retained stderr")
            packages = json.loads(metadata.stdout)["packages"]
            external = [item for item in packages if item["name"] != "fret-registry-transport-consumer"]
            source_root = (cargo_home / "registry" / "src").resolve()
            if not external or any(
                item["source"] != "registry+https://github.com/rust-lang/crates.io-index"
                or not Path(item["manifest_path"]).resolve().is_relative_to(source_root)
                for item in external
            ):
                raise RuntimeError("control resolved a dependency outside the isolated registry source")
            allowed = {
                (item["name"], item["version"], item["archive_sha256"])
                for item in receipt["packages"]
            }
            consumed = set()
            for item in tomllib.loads((consumer / "Cargo.lock").read_text())["package"]:
                if item["name"] == "fret-registry-transport-consumer" and item.get("source") is None:
                    continue
                identity = item["name"], item["version"], item.get("checksum")
                if item.get("source") != "registry+https://github.com/rust-lang/crates.io-index" or identity not in allowed:
                    raise RuntimeError(f"consumer lock differs from preparation receipt: {identity}")
                consumed.add(identity)
            if ("fret-core", core["version"], core["archive_sha256"]) not in consumed:
                raise RuntimeError("consumer lock is missing the exact prepared fret-core archive")
            executed = run("control-run", ["run", "--frozen", "--quiet"], consumer, cargo_home)
            if executed.returncode != 0 or executed.stdout.strip() != "PACKAGED_FRET_CORE 3 4":
                raise RuntimeError("packaged support-package execution failed")
            results.append({"case": case, "outcome": "pass", "registry_packages_resolved": len(external)})
        else:
            rejected = third_party if case == "corrupt-third-party-archive" else core
            identity = f"{rejected['name']} v{rejected['version']}"
            expected = (
                "no matching package named `fret-core`" if case == "missing-fret-index"
                else f"failed to download `{identity}`" if case == "missing-fret-archive"
                else f"failed to verify the checksum of `{identity} "
            )
            if metadata.returncode == 0 or expected not in metadata.stderr:
                raise RuntimeError(f"{case}: expected Cargo rejection {expected!r}; inspect retained logs")
            results.append({"case": case, "outcome": "expected Cargo rejection", "exit_code": metadata.returncode})
        print(f"{case}: {results[-1]['outcome']}", flush=True)
    summary = {
        "scope": "support-package transport controls only; TestApp/native/Extension/cold-author/U24a remain unverified",
        "registry_receipt_sha256": hashlib.sha256(receipt_bytes).hexdigest(),
        "macos_sandbox_profile_sha256": hashlib.sha256(args.macos_sandbox_profile.read_bytes()).hexdigest() if args.macos_sandbox_profile else None,
        "cases": results,
    }
    (output / "results.json").write_text(json.dumps(summary, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
