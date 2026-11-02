# U24a packaged descriptor-profile evidence

Date: 2026-11-02. Tool base: `8511be8494b007a3a0002816ba41aa26aafdb4bf`.
Original producer: `19cc6ac6a6a51065227b5609426e79d7385c419c`.
Scope: authenticated mirror acquisition and a maintainer-controlled inert descriptor program.
No TestApp, native/restart, third-party Extension lifecycle, cold-author or root admission follows.

The [progress](../../U24A_PROGRESS_2026-11-02_PACKAGED_DESCRIPTOR.md) keeps the original two TLS
failures immutable. A subsequent curl request succeeds with HTTP200/TLSverification0. The small
helper change retries only timeouts, at most3 attempts with1s/2s backoff and30-second urllib socket
timeout; an external900-second bound controls the actual acquisition. Three focused regressions
pass, including persistent exhaustion and immediate HTTP/certificate rejection. Completed bounded
source review finds no confirmed P1/P2; archive/index/lock/source/receipt validation is unchanged.

The actual new acquisition exits0 with89 original locked archives,13 Fret and76 third-party, using
the original byte-identical docking lock and real archive hashes. It happens to need no retries,
so the success does not prove that retry caused recovery. Every archive and selected index row
is checked against the completed preparation receipt before consumption. Full plain upstream
index documents and their hashes remain in that receipt-bound mirror.

The independent consumer starts outside the checkout with an empty Cargo home and its own Cargo
lock. A single harness replacement selects this mirror; dependencies use exact registry versions.
Actual sandbox probes deny checkout, old cache and network before Cargo. Metadata resolves49
registry dependencies, including six Fret packages, all under its new registry source. Each lock
identity/checksum belongs to the preparation receipt. The profile excludes UI/host/renderer and
runtime legacy-model while selecting only the docking contract feature.

The original descriptor source actually runs; it only builds an inert definition. Two actual
compiler commands reject DockSurface, Model, WeakModel and root model with E0432. The successful
build's actual rustc dependency file excludes all six Model sources while retaining Entity,
Resource store and ExtensionPoint controls. This is packaged source-compilation evidence, not a
size/time/memory result or complete Extension install/replace/uninstall journey.

The archive retains exact tool changes, regressions, reviews, acquisition and Cargo commands,
all original locked mirror inputs, the receipt, independent manifest/config/lock, source diagnostics
and compiler artifacts. Target build products and the redundant extracted Cargo-home/cache copy
are excluded; their original temporary directories are preserved. The isolated target is necessary
under checkout/cache read denial and does not alter the repository's ordinary shared-target rule.
Pinned Rust1.92, one Cargo job and disabled incremental compilation apply. Prior support-package
smoke/corruption controls are not rerun. Complete U15a/U15b/U24a/U29 and final coherent V1 closure
remain open.

Completed bounded evidence review finds zero confirmed P1/P2 and independently checks actual
source paths/graph, compiler case/spans and saved dep-info. It does not re-certify all89 archive
bytes, historical empty-home state or on-disk six-file inventory; those remain distinct parent-run
records. The consumed source byte-matches the frozen original fixture. Two failing Cargo compiler
commands reject four named symbols, not four separate rustc errors. The silent successful
contract-binary run must not be promoted to provider callback or lifecycle evidence. Own-base
surface, ADR/workstream/teaching and whitespace pass without rule or budget changes.

Sealed [`raw-validation.zip`](raw-validation.zip): 349 entries / 22,384,751 uncompressed
bytes, 17,154,835 archive bytes. SHA-256:
`e6765f8d9caf81fafa8474d6c8daa3a718c167183d36776646fcadd396269741`. The [member manifest](raw-validation-manifest.json)
records every byte count and hash; all members are re-read and verified. Target products and
redundant extracted Cargo-home data are excluded; complete original mirror inputs are included.
Source/document snapshots precede this footer. The raw directory `/tmp/fret-u24a-index-acquisition-20261102` is SEALED
and receives no further writes.
