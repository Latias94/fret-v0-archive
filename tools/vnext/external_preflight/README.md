# Locked archive transport

This maintainer tool prepares a Cargo local registry from explicit Fret `.crate` inputs and a
Cargo-generated lockfile. It is a transport foundation for U24a, not release-root admission,
TestApp, native startup, Extension or cold-author acceptance. The current `fret` facade still
requires its U15a source/dependency cut before the actual packaged TestApp journey.

Use Python 3.11 or newer (`tomllib` is required). The tool uses only the Python standard library.
It does not install packages, publish archives, alter the checkout's Cargo configuration, resolve
SemVer requirements, infer features or implement a Rust/API checker.

1. Run `cargo package --locked -p <package>` on the producer. Freeze its generated archive and
   extract the archive's `Cargo.lock` as a separate input without changing the archive. For a
   multi-package graph, supply every local Fret archive named by that Cargo-generated lockfile.
   The supplied lock must byte-match an embedded lock of at least one named archive; other
   archives need not have identical locks. Archive roots must match their normalized identity.
   A path/Git/non-crates.io source or a missing local package fails preparation.
2. Prepare a new directory. All third-party archives must already be in the named crates.io
   archive cache. The default producer-side index fetch uses public HTTPS and a 30-second timeout
   per attempt. Only connection/response timeouts retry, up to three attempts with 1s/2s backoff;
   each retry is recorded on stderr. HTTP, certificate, index and checksum failures do not retry.
   It retains the complete original plain index documents. Replaying
   those documents through `--replay-from <prepared-registry>` needs no network and verifies
   their hashes against that registry's original receipt. Retain that receipt as the input trust
   anchor; a caller-supplied snapshot and receipt cannot independently authenticate themselves.
3. Give the independent consumer one `.cargo/config.toml` containing the two source tables below.
   Use a new empty `CARGO_HOME`, an independent consumer directory and its own generated lockfile.
   `--offline` resolves that lock; subsequent execution uses `--frozen`. No path/Git dependency,
   patch/replace, workspace inheritance or copied framework checkout is part of this consumer.

```text
python3.11 tools/vnext/external_preflight/prepare_registry.py \
  --lockfile /absolute/staging/Cargo.lock \
  --fret-archive /absolute/staging/fret-core-0.1.0.crate \
  --registry-cache /absolute/cargo/registry/cache/index.crates.io-... \
  --output /absolute/new-local-registry
```

```toml
[source.crates-io]
replace-with = "fret-preflight"

[source.fret-preflight]
local-registry = "/absolute/new-local-registry"
```

Preparation preserves every archive byte. A third-party archive's SHA-256 must match both the
input lock and its actual crates.io index entry. Only the selected versions' original JSON lines
enter the local index; full fetched documents and their hashes remain under `provenance/`.
Fret index entries come from the archive's normalized `Cargo.toml`, preserving dependency aliases,
kinds, targets, default/optional features, feature expressions, links and Rust version. Unknown
dependency fields and other registries are rejected. Cargo owns resolution and feature/target
semantics. A supplied archive's producer provenance still needs separate evidence; the tool
cannot establish that an arbitrary input was created by Cargo.

The harness source combines mirrored crates.io entries with newly synthesized Fret entries.
It is a local experimental transport source, not a claim that an unpublished Fret identity is
already part of crates.io or that the whole source is an exact subset of crates.io.

`provenance/receipt.json` is written only after successful preparation. A failed output directory
remains available for diagnosis and cannot be reused; choose a new directory. Neither that receipt
nor the package set in the input lock declares a supported public root or complete journey.

The frozen support-package consumer uses only `fret-core 0.1.0`. Its gate copies the mirror per
case and creates six separate empty Cargo homes: ordinary resolution/execution, missing Fret
archive, corrupted Fret archive, corrupted third-party archive, missing Fret index, and corrupted
Fret index checksum. Negative cases require the corresponding actual Cargo diagnostic.
Every baseline copy is first checked against the fixed preparation receipt's archive and index
line hashes. The successful consumer's registry lock identities/checksums must be a subset of
that receipt and include the exact Fret archive; the mirror may contain unused locked packages.

```text
python3.11 tools/vnext/external_preflight/test_transport.py \
  --registry /absolute/new-local-registry \
  --output /absolute/new-consumer-evidence \
  --target-dir /absolute/shared-target
```

The gate records exact Cargo arguments, exit codes, explicit environment changes, stdout/stderr,
metadata source paths and the consumer's own lockfile. It removes inherited `CARGO_*` variables
apart from its named build/cache settings and rejects ancestor Cargo configuration files.
It removes compiler/flags overrides and explicitly disables compiler wrappers, recording the
removed variable names without their values. This prevents a host runner or wrapper from
replacing the fixture's actual execution.
On macOS, `--macos-sandbox-profile <file>` optionally
applies `sandbox-exec` to every Cargo process. A campaign claiming inaccessible checkout/cache
must separately prove its policy denies those reads and permits only its intended shared target;
the ordinary cross-platform gate alone proves resolved registry paths, not filesystem denial.

This control omits the taught `fret` facade, UI lifecycle, real native surface, supervised restart,
separately packaged Extension, evaluator independence and authoring scorecard. Those remain the
actual U24a obligations; do not relabel this control as their acceptance.
