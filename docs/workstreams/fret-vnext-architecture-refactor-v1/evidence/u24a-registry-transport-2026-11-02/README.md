# U24a support-package transport evidence

Date: 2026-11-02. Producer source base: `aa499d5686906ec1c0f7bdaf2d3c76c96ba79ad1`.
Scope: maintainer archive/local-registry transportation only. Complete U15a/U24a, public TestApp,
native startup/restart, third-party Extension, release-root admission, cold authors and U29 remain open.

The [progress note](../../U24A_PROGRESS_2026-11-02_REGISTRY_TRANSPORT.md) and
[tool instructions](../../../../../tools/vnext/external_preflight/README.md) own the bounded
repro/gate. Cargo 1.92 and Python 3.14 run on this macOS machine, with one Cargo build job.
The producer uses the existing workspace target. The isolated small consumer uses a temporary
target after the original shared-target access rejection; no workspace target is cleared.

The original `cargo package -p fret-core --locked --offline` succeeds with Cargo's unpacked
verification. The exact unchanged archive SHA-256 is
`f8a9d7b1d95f31706a6f78dea059d193d38b8f7fb9bc4d607f8930a86d6fc7d3`.
Its embedded lock names 27 packages: one local Fret package and 26 checksum-verified crates.io
dependencies. Default HTTPS index acquisition and hash-bound offline replay pass. The consumer
generates its own lock, with 23 registry dependencies, and actually runs geometry assertions.
Five independent Cargo negatives each reject with exit 101 and their expected package diagnostic.

Additional preflight controls reject raw-index drift, third-party archive corruption, an unbound
input lock, archive/index drift from the receipt and ancestor Cargo configuration. The earlier
foreign-source rejection remains historical after the new lock-binding check moves that malformed
input's rejection earlier. A final successful actual consumer with invalid wrapper, flags and
runner environment records their removal and effective empty wrappers. These preflight results
are distinct from the five real Cargo rejection cases.

The sandbox's actual read controls deny checkout/global registry-cache contents with
`Operation not permitted`; its policy also denies network. The first consumer run fails because
old shared-target dependency information references the denied global cache. That original
failure, its application source and logs remain in this evidence. The initial/intermediate Python
orchestration source was not frozen before each exploratory run; only final reviewed tool sources
have exact archived snapshots. No latency or frozen campaign comparison is inferred from them.

Independent Codex design/source reports preserve two P1 and two P2 findings and their fixes.
The final bounded source review closes them and reports no remaining P0-P2. Actual runs are the
parent's separate evidence; the reviewer does not certify runtime results it did not execute.

Workspace formatting, fixture rustfmt and isolated consumer all-target strict Clippy pass.
Layering (105 roles), topology (106 packages), retained debt (9/9), own-base surface delta,
ADR graph, workstream state (five manifests), strict skills (19), teaching and whitespace checks
pass. The frozen inherited surface comparison still reports the same 14 violations, exit 1;
this slice changes neither its checker/rules nor its comparison ref/budgets and does not claim
complete repository-policy acceptance.

The evidence archive includes the original Fret archive, one complete prepared 27-package
transport source, retained plain upstream index documents, command/output records, consumer
manifests/locks/configurations, exact final source, sandbox policy/capability and review reports.
It omits compiled targets, Cargo homes and repeated full mirror copies; identities and actual
Cargo metadata/diagnostics retain the consumed and intentionally corrupted cases. This local
experimental source combines authentic third-party and synthesized Fret entries; it is not an
assertion that an unpublished Fret identity is present in crates.io.

Sealed artifact: [`raw-validation.zip`](raw-validation.zip), 343 entries / 5,368,403
uncompressed bytes; archive size 2,389,827 bytes. SHA-256:
`035684c457a372074bdef4c42ffccd5e7e14b3703a978d78277f86225dce29ea`.
The [manifest](raw-validation-manifest.json) records every member's byte count and SHA-256;
archive integrity and every member are independently re-read after writing. The sealed export
is `/tmp/fret-u24a-registry-transport-20261102/evidence-export`; no further writes belong there.
