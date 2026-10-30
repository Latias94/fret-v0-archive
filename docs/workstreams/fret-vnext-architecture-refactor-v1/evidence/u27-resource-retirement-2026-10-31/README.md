# U27 renderer-service retirement evidence

This receipt covers explicit service-backed disposal of old publication resources after custody
handoff and before code-retention proof/activation. The baseline is kernel-custody commit
`7dacde702440625a339df9917f3b123b2be17e7a`. U27/U26/U29 remain open.

Two actual runtime failures precede the corrections. Old partial publication leaves dirty text
live after retirement (nextest exit 100). The first cleanup implementation also allows a second
two-Window shutdown to report zero-window success after a release-completed-before-panic fault
(exit 100). Both reds, source snapshots, independent finding and subsequent fixes remain in the
raw archive. Signature/import/module-path and lint failures are retained separately.

The implementation lends the exact native target's services through ordinary republication and
close, visits every old node slot/deferred kernel after the selected kernel/VirtualRow moves,
then destroys code-bearing products and accepts proof. Ambiguous release failure quarantines
remaining custody and enters the existing sticky recovery fence. The failed lifecycle plan and
legacy all-Window owner persist failure state rather than retrying an unknown external release.
The ordinary hidden publish/close/shutdown/epoch seams require their actual resource namespace;
there is no compatibility wrapper, new registry, scene collector or renderer-reset substitute.
ADR 0338/0345 record the separate service, surface and code-retention obligations.

Focused owners pass 25 cases, and the same-plan lifecycle close fault plus all publication custody
cases pass nine. Selected UI all-target runs pass 1,716 without diagnostics and 1,725 with it;
both omit two previously passed deep-stack cases and the existing manual case. Strict all-target
UI lint passes in both modes. Cross-crate lint includes the facade, primitives, recipe, native host,
render contract and optional heap probe. The wasm host's test target compiles; no browser run is
claimed.

The broader facade/primitives/shadcn/native-host/default-probe batch records **2,136 passes,
three failures and five skips**. Three unchanged shadcn README-policy expectations fail; their
include_str inputs/assertions are byte-identical to baseline and remain unmodified. That retained
comparison is not an independently executed historical full Cargo run, and the batch is not
described as green. Backend/window smoke cases that use their own opt-in display guards do not
become actual-display evidence from this run.

Two required-adapter owner tests pass on Apple M4 / Metal with fixed bundled fonts and the
released-blob cache disabled. The direct Renderer case checks two owner slots sharing one ID plus
four distinct revisions, balancing old/full-replacement and close references before Renderer
destruction. The native case drives startup, child creation, local update and two root/global
updates through NativeLifecyclePort; the same live WgpuBackend services are used throughout.
Its five `(Text ops, unique IDs, live blobs)` observations are
`(7,5,5), (8,6,6), (8,6,6), (8,6,6), (8,6,6)`. UI close borrows services after release starts and
reaches zero blobs before acknowledgement, while Renderer remains alive; close/final exit pass.

These tests use injected unit surface/render/present hooks. They do not create an OS surface,
submit GPU commands, measure GPU completion/presentation, execute a rebind or establish complete
renderer/GPU memory budgets. Blob-table zero is not shape-cache/RSS/VRAM zero. The tracked-service
fault tests prove exact release/custody/fencing, not eventual reclamation of deliberately
quarantined recovery products. Manually warmed detached candidates still require explicit disposal.

`manifest.json` records archive entries and hashes. `raw-validation.zip` preserves the original
producer/seed coordinates, actual reds, corrected owner sources, commands, output, adapter reports,
unchanged policy inputs, independent reviews and final checks. Binaries/target output are excluded.
See [the progress record](../../U27_PROGRESS_2026-10-31_RESOURCE_RETIREMENT.md) for exact proof scope
and remaining physical-locality, maintained-validation, release-cost and packaged-author gates.
