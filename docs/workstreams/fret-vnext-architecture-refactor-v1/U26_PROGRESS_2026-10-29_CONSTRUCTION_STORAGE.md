# U26 progress: construction work and shallow ownership snapshots

Status: Implemented; affected-chain validation and review complete. Successful actual-GPU export remains
pending while the reference desktop is locked. U26 remains open.

Date: 2026-10-29

Preceding source: `58ebf29f82`; retained-predicate observations: `8c959cd472`.

## Owner observations

`WindowUiConstructionWork` follows an optional mutable borrow through detached publication
mounting and preserved-shell construction. It records completed frame-record writes/replacements,
preserved-record clones, successful shell-kind probe/reconstruction clones, and the existing
`Arc<[NodeId]>::from(&[NodeId])` child-directory constructions, input elements and logical payload
bytes. The unchanged-children return runs before construction accounting. Empty slice constructions
count as operations with zero payload bytes. No clone or child construction is added for sampling.

Record writes include repeated/replacement writes and work completed before a later rejection.
Shell clones cover the eligibility probe as well as the subsequent lowering; counting only the
final preserved records would miss one of those constructions. These are explicit source-operation
counts, not allocator calls or proof of physical machine-level memcpy. Slice payload bytes exclude
Arc headers, allocator rounding and nested payloads; record/element-kind deep clone bytes remain
unknown. Legacy mounting/reconciliation, detached virtual-row builds outside the ordinary mounting
path, initial startup before host-frame measurement, and other directory/reference operations remain
outside these counters.

The O(1), allocation-free frame snapshot separately reports record entries/slot capacity, distinct
reverse identities/hash capacity, child-directory entries/slot capacity and accessibility stamp
entries/slot capacity. The pinned `slotmap` implementation reports backing slot-vector capacity
minus its sentinel, including vacant slots. Hash capacity is semantic entry capacity, not buckets.
Neither value is an allocated-byte total. SmallVec spills, child Arc payloads, nested record data,
tree/element state and other publication products are excluded.

Publication snapshots retain the exact runtime publication ID, frame counts/capacities and placement
map counts/capacity. Latest observations are named current-before, candidate-before-commit,
current-at-commit and retired-before-destroy. The source stays current while a transfer guard holds
it outside the publication map. A candidate is recorded as committed only after `runtime.publish`
succeeds. Retirement is completed only when the UI destruction/retention release returns its proof;
failure or forgotten custody leaves a pending/failed count rather than claiming release. This count
is scoped to measured commits in the frame, not a global allocation-leak census.

The snapshots are latest per boundary and can come from different attempts in one host frame; they
are not a simultaneous live set, peak or deduplicated heap total. Lifecycle-store directories are
sampled separately before/after measured republication, once for the whole store across all Windows.
They must not be summed once per publication. Probe publication IDs are opaque Debug strings for
within-run identity joins, not a persisted parseable ID format.

All observations remain default-off and outside retained products. No tree debug telemetry, extra
retained audit, allocation framework or recursive heap estimator is introduced. The existing safety
predicates, exact-head checks, transaction ordering, first-fault behavior and cleanup remain intact.
Probe schema 2 receives additive `ui_work.construction`, `storage` and shared-store samples; old
receipts are unchanged. Diagnostic overhead remains part of its own measurement series.

## Proofs and validation

The child-directory proof failed before wiring with zero constructions instead of one. The existing
real nested-placement proof then failed in the already-built test binary with zero preserved-record
clones instead of six; the first nextest run stopped after its child-directory failure and did not
run the nested proof. The two red receipts are separate.

The tests also cover unchanged Arc identity, changed/empty child input, disabled observations,
full-root mounting versus shell cloning, record/reverse-identity rebinding and retained empty
capacity, source-preserving rejection followed by retry, and failed retirement without activation
or replacement of the original restart reason. Existing safety assertions remain present.

```text
cargo nextest run -j 1 -p fret-ui --no-default-features --lib --no-fail-fast
cargo nextest run -j 1 -p fret-ui --no-default-features --features diagnostics --lib --no-fail-fast
cargo nextest run -j 1 -p fret-host-winit -p fret-vnext-render-probe
cargo clippy -j 1 -p fret-ui -p fret-host-winit -p fret-vnext-render-probe --all-targets -- -D warnings
```

The UI library passed 1,585 tests without diagnostics and 1,594 with diagnostics. Host/probe
passed 86 tests. After the three Clippy-only final-borrow moves, six focused proofs passed again.
The subsequent complete-placement coverage fix extended one existing lifecycle test without
changing production behavior; all seven focused proofs then passed in each diagnostics mode.
Strict Clippy with denied warnings passed across UI/host/probe all targets after that fix.
Formatting/diff, layering, topology, retained-debt, workstream/ADR and skill-anchor checks passed.
These are affected-chain checks, not a full workspace or differential GPU pixel campaign.

Five simplification lenses produced two distinct code simplifications and removal of three
redundant implementation comment blocks; all proof tests remain protected. Formal review
`u26-construction-storage-7u16w6og` collected seven Codex reviewers and one independent validator.
The validator confirmed one P2 coverage gap on enabled complete-placement observations. The
caller extended `lifecycle_complete_root_placement_republishes_without_outer_root_authoring`
to check two independent measured frames, real source/current IDs, mounted records, zero shell
clones and completed retirement. Original routing, activation and final-exit assertions remain.
The original report preserves that finding; a separate bounded follow-up confirms the fix and
the three final-borrow moves with no new finding. No actionable finding remains. All handles
are closed and no external-provider review ran. Actual GPU export and overhead remain unverified.
The [validation archive](evidence/u26-construction-storage-validation-2026-10-29/README.md)
preserves raw failures/green runs, original review, the confirmed coverage finding and its fix.

## Remaining evidence

The preceding [inventory GPU attempts](evidence/u26-inventory-visits-2026-10-29/README.md) all failed
before first presentation with the desktop locked. They do not validate this source. Actual-GPU
export will resume after a display-state change, preserving all failed receipts.

An external [allocation-tool feasibility attempt](evidence/u26-allocation-tool-pilot-2026-10-29/README.md)
against an existing UI test binary timed out and produced an incomplete trace that standard TOC
export could not read. Target execution was not confirmed and no allocation metric was obtained.
It retains its development source status and is not assigned to this implementation retrospectively.

Actual allocation/copy bytes, deep live storage and complete resource ownership, every inventory
field and directory/reference operation, the remaining workload matrix, diagnostics-off release
campaign and cold-author/package gates remain open. These snapshots inform a later bounded storage
experiment; they do not satisfy the publication MiB envelopes or justify removing safety scans.
ADR 0345 remains unimplemented and no U29 Continue/Simplify/Narrow decision is declared here.
