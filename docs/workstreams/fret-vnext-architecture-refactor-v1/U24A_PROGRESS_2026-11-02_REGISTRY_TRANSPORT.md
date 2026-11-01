# U24a: locked archive transport foundation

Date: 2026-11-02. Source base: `aa499d5686906ec1c0f7bdaf2d3c76c96ba79ad1`.
Status: one maintainer support-package transport control passes. U15a, U24a and U26-U29 remain open.
The real TestApp/native/Extension journeys and early release-root ledger are not admitted here.

## Continuation assumptions

| Assumption | Evidence | Confidence | Consequence if wrong |
| --- | --- | --- | --- |
| Continue the existing lane rather than create a second release lane. | Active `WORKSTREAM.json`, current plan U24a and TODO. | Confident | Work could be assigned to an obsolete execution owner. |
| Complete TestApp packaging is blocked by the real facade's app/kit dependency island. | `ecosystem/fret/Cargo.toml`, U15a consumer evacuation and retained source modules. | Confident | A support-package success could be mistaken for facade packageability. |
| The intended defaults-off TestApp need not include the repaired Parley. | UI/runtime/TestUiServices manifests; actual post-cut package resolution remains required. | Likely | A newly observed optional/target/archive edge must be resolved at its source owner before that journey. |
| Cargo archives, lockfiles and registry checksums can establish a useful smaller transport boundary now. | Cargo 1.92 package/source-replacement/index contracts and `fret-core`'s versioned support dependencies. | Confident | Stop on the actual package/registry failure; add no replacement facade or rewritten archive. |
| An OS run is not currently admitted. | Fresh passive `ioreg` observation at `2026-11-01T23:04:49.370039Z`: locked/on-console, no session intervention or native child. | Confident | Recheck passive admission before an actual native run; retain the frozen protocols. |

## Selected boundary

The implementation is
[`prepare_registry.py`](../../../tools/vnext/external_preflight/prepare_registry.py), with
[`test_transport.py`](../../../tools/vnext/external_preflight/test_transport.py) as its finite
support-package consumer gate. The producer uses actual `cargo package --locked --offline`,
including Cargo's unpacked compilation verification. Its unmodified archive and embedded
package-specific Cargo lock provide the local package and mirror identities. No release-wave
version change, package-disposition admission, fork-distribution exception or facade rewrite is
part of this slice.

Third-party archives come from the existing cache and must match both the locked checksum and
the original public crates.io index entry. Selected index JSON lines remain unchanged; full
fetched index documents are retained for an offline preparation replay. Fret entries map only
the normalized package manifest to the documented index fields. Dependency requirements and
feature/target expressions pass through to Cargo; unsupported fields/sources fail rather than
being interpreted by a homemade resolver. Archive roots match their normalized identity, and
the supplied lock byte-matches an embedded archive lock. A preparation receipt proves checked
inputs, not independent producer provenance or public release admission. The source combines
authentic third-party entries and synthesized Fret entries; it does not claim that unpublished
Fret identities already exist in crates.io.

Each consumer case uses a copied registry, new directory, empty Cargo home and one local-registry
source replacement. The positive case generates its own lock, verifies every dependency's Cargo
source/manifest path and executes a concrete core geometry operation. Each baseline copy's
archive/index hashes and the consumer's resolved lock identities bind to the fixed receipt.
Inherited ancestor Cargo configuration is rejected; compiler/flags/runner overrides are removed
and both compiler wrappers are explicitly disabled. Missing/corrupted archive
and index controls must produce actual Cargo failures, independently of preparation failures.
The macOS campaign additionally checks a sandbox denying checkout/old-cache/network access.
Other platforms may run the same Python/Cargo gate
without claiming that macOS filesystem restriction.

## Execution and remaining gates

Initial `cargo package -p fret-core --locked --offline` passes, including archive verification:
61 files, 636.0 KiB before compression. Frozen archive SHA-256:
`f8a9d7b1d95f31706a6f78dea059d193d38b8f7fb9bc4d607f8930a86d6fc7d3`.
The archive lock names one local Fret package and 26 crates.io packages. Default HTTPS preparation
and receipt-bound offline replay both succeed with unchanged archive/index bytes. The consumer's
own Cargo lock resolves 23 registry dependencies, a subset of that prepared mirror.

| Boundary | Executed result |
| --- | --- |
| Real positive consumer | Independent metadata/lock and actual `--frozen` execution PASS; `PACKAGED_FRET_CORE 3 4` follows rectangle interior/right-boundary assertions. Every dependency manifest is under the fresh Cargo home's registry source. |
| Five actual Cargo negative cases | Missing Fret archive, corrupted Fret archive, corrupted `serde` archive, missing Fret index and incorrect Fret index checksum each produce the exact expected package diagnostic and exit 101, using separate mirrors and empty homes. |
| Replay/preparation controls | A raw index semantic edit with unchanged archive checksum and a corrupted third-party cache fail before completion. An earlier foreign-source rejection remains historical; the final input-lock binding also rejects an unrelated lock before copying. No failed preparation has a completion receipt. |
| Consumer input controls | Archive/index drift from the receipt and an ancestor runner configuration fail before any Cargo command. An actual successful run with deliberately invalid wrapper/flags/runner environment records their removal and both effective wrappers empty. |
| OS sandbox | Actual checkout and global registry-cache reads return `Operation not permitted`; network is denied. The initial shared-target control fails when old dependency information tries to read the denied global cache. That failure is retained. Only this small consumer graph uses a temporary target afterward, with one Cargo job and no workspace target cleanup. |
| Independent Codex source review | Two P1 findings (execution overrides and receipt/consumer binding) plus two P2 findings (archive/lock identity and synthesized-source wording) are fixed. Final bounded review reports no remaining P0-P2. |
| Affected Rust checks | Workspace `cargo fmt --all -- --check`, fixture rustfmt and isolated consumer all-target strict Clippy PASS. No production Rust module changed and no workspace-wide recompilation is required for this tool slice. |
| Repository checks | Layering, topology, retained debt, own-base surface delta, ADR graph, workstream state, strict skills, teaching and whitespace PASS. Frozen inherited surface policy remains FAIL in the same 14 categories; checker/rules/ref/budgets are unchanged. |

The [evidence receipt](evidence/u24a-registry-transport-2026-11-02/README.md) retains the original
failure, preparation/consumer command records, actual Cargo diagnostics, exact source snapshots,
original Fret archive and prepared-registry identity. Consumer caches and build artifacts remain
outside Git; their package identities/checksums and Cargo metadata/locks are retained. Repository
boundary/document gates are recorded separately in that receipt.

The U15a owner-import candidate remains separate and unadmitted under its recorded surface-gate
conflict. No source/gate waiver is adopted. The defaults-off packaged TestApp requires the actual
atomic facade cut and normalized/resolved package graph. Public native startup/restart,
Parley's admitted native/GPU distribution, UI-free Extension packaging, cold-author scoring,
early root admission and complete U24a/U29 acceptance remain open.
