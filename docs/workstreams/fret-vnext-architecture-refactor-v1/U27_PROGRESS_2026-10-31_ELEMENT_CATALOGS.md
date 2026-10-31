# U27: Closed element-state catalogs in ordinary phases

Status: Bounded implementation with reviewed correctness, affected-owner gates and exact-source
allocation observations.
U26/U27/U28/U18a/U24a/U29 remain open.

Date: 2026-10-31 (Asia/Shanghai).
Source baseline: `66850ac6a5c2d7d906da5fc2603ad884e94fa13b`.

## Selected ownership boundary

The element-state owner previously walked six catalogs after every ordinary dispatch/layout/paint
to classify values that are already closed by their concrete representations. Those walks do not
validate current Node attachment, exact key equality, timer authority or scoped Resource freshness.
All such behavioral checks keep their existing owners.

The selected ordinary-only predicate admits the exact schemas of environment revision/change
keys, timer target IDs, node identity records, element-root geometry and owned canonical keys.
The outer owner still names every retained field; leaf records exhaustively name and constrain
their scalar/ID/geometry fields. Canonical key/file data remains privately owned. A schema change
must reopen this admission. No validity boolean, epoch, remembered audit, broad proof trait or
new public API is introduced.

The shared implementation preserves original short-circuit order and all dynamic predicates:
opaque typed stores, four legacy observation maps, shared ScrollHandle borrow probes, concrete
kernel state, VirtualRow/cache membership and all remaining retained products. Ordinary phase
selection is explicit and independent of the immutable Frame proof. A revoked or foreign Frame
still runs its original Frame audit; the new catalog classification cannot certify mutable
kernel state or supply Window/publication authority.

Default construction, explicit diagnostics, source/target admission and destructive lifecycle
inventories keep the full catalog oracle. Optional counters count actual entries immediately
before those full predicates; early dynamic rejection leaves entry counts unchanged. Separate
normal/full owner-call counters include those early failures and do not claim a proof was used.
The probe exports all counters and its existing real local-update cycle requires ordinary calls
and zero catalog entries after both input events, layout and paint.

## Rejected slot-only node census

A parallel read-only audit rejects applying a cached node/kernel count to the current raw
SlotMap boundary. A removed node can remain alive outside the map, and a raw mutable Node or
whole-slot replacement can introduce an unbound value; equal counts do not establish membership.
Kernel leases also need accounting through transfer and potentially panicking destruction.
Frame sealing is not node evidence.

A separate private node-storage prototype is isolated in its own worktree. It must encapsulate
the actual map, allow only closed metadata projections and counted kernel custody, and preserve
Unknown/borrowed/panic fallback before any later cutover. No node census is used by this catalog
change. Its independent source review additionally rejects replacement-capable `&mut NodeKernel`
access: revoking a summary does not account for an original kernel extracted with `mem::replace`
while a clean substitute is restored. That uncompiled sidecar remains unaccepted pending a
restricted mutation interface and validation. Full UiTree inventories, other element-state scans,
publication catalogs, complete target directories, and all remaining U27 locality and cost
obligations remain.

## Validation status and original failures

Eight new element-owner tests compare normal/full outcomes with populated catalogs, catalog
mutation/aging, exact canonical-key conflict behavior, opaque state and legacy observations,
retained concrete state and reentrant/panicking destruction. An additional scroll-owner test
holds the actual shared RefCell borrow in both next/rendered state buffers and requires both
predicates to reject before entering the catalogs. Existing publication tests exercise complete,
foreign/revoked Frame, static-pointer rejection, and the actual published layout seam.

The first strict Clippy run finds the previous default full predicate unused after routing every
full call through the optional counting wrapper. The fix preserves the actual unmeasured default
entry for full callers and uses the counted method only when a destination exists. No lint allow
is added. A subsequent compile identifies a missing private mode import and an exhaustive old
counter literal needing the three new fields; those test integration errors are corrected.
Original outputs are retained. The focused owner run passes all 13 selected tests across the
element, shared-scroll and publication boundaries. It skips 1,750 unrelated tests. Strict default
all-target UI Clippy passes. An independent source review reports no outstanding must-fix for
the final reviewed catalog bytes; its compilation finding and the repair are retained.

The default UI/native-host all-targets suite passes 1,843 tests, with one existing manual skip;
both 20,000-deep small-stack tests execute. Facade plus heap probe passes 144 tests, with six
existing manual skips. Three selected required-adapter tests pass on Apple M4 / Metal, with
system fonts and the released-blob cache disabled: renderer Text ownership, native-service
retirement, and the two independently device-backed authored offscreen Windows. The last test
submits/completes/reads actual GPU output; the two retirement tests exercise actual renderer
resources and release hooks without GPU submission or OS presentation. Eighteen unselected
probe tests are skipped in that separate hardware run. Diagnostics UI passes 1,769 tests with
three skips: one manual test and the two deep-tree tests already executed in the default suite.
Strict all-target diagnostics UI and facade/heap-probe/native-host Clippy pass. Workspace
format checking, layering105, topology106, ADR supersession, workstream5 and skills19 checks pass.
No full workspace suite is claimed.

The counted Full oracle is not the old uninstrumented cost baseline. The six leaf predicates
are total under their current schemas, so optimized old code may already omit some loops. An
observable per-entry increment can force those traversals to execute in the counted oracle.
Normal/Full entry counts establish the intended routing and predicate equivalence; they do not
establish avoided CPU loads, elapsed-time savings or a release performance improvement.

## Development allocation observations

The same prebuilt heap-probe executable runs both existing ignored evidence workloads directly,
without rebuilding between runs. SHA-256:
`3cc6aea188468b8c14aaf2984ff64a7f56e70f00abcf15bf62bcacd4a62a319d`.
All 1,145 explicitly selected source/WGSL/font/config/lock files and the executable match before
and after both runs and again after the complete measurement sequence. A local copy preserves
the measured executable independently of later target-directory builds; executables are excluded
from the repository archive. This is scoped local custody for a development test artifact, not
an exhaustive build attestation or frozen release tuple.

The isolated warmed 1,000-row update requests 19,031,102 bytes / 4,857 allocation events. The
subsequent actions, close and explicit final exit pass outside that isolated profile. The complete
three-scale workload also passes all seven actions at each scale, Window close and final exit:

| Requested rows | Local requested bytes | Allocation events | Measurements performed | Full tree-node visits | Ordinary element-state calls / catalog entries |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 2,179,830 | 1,197 | 6 | 1,632 | 4 / 0 |
| 1,000 | 19,031,102 | 4,857 | 6 | 16,032 | 4 / 0 |
| 10,000 | 173,745,502 | 40,920 | 6 | 160,032 | 4 / 0 |

These local byte/event counts equal the historical native-manifest workload-3 observations.
They are allocation context, not a same-source CPU-time comparator. The complete run requests
5,336,541,545 bytes / 4,369,362 events, reaches a tracked byte peak of 611,006,175 and ends with
42,325 tracked bytes / 124 blocks. Its requested, peak and end bytes are each 504 bytes higher
than that historical record, with unchanged event/end-block counts.

Independent allocation review finds no material inconsistency in the 1,145 source hashes, nine
candidate source copies, executable/artifact/custody, raw PP totals or 100 new exported-delta
equations. These are inspected evidence checks, not newly executed tests. All 21 frame deltas
match the corresponding historical observations. The complete +504 requested/peak/end bytes
reside at one retained RawVec allocation point: 32,592 bytes / three blocks versus 32,088 / three.
The other 9,733 bytes / 121 blocks are the same default-theme cache, accounting for every final
tracked byte and block. Each complete cycle adds 168 bytes in that scalar-evidence allocation,
while the narrower measured frame windows stay unchanged.

The source adds three `u64` fields to the visit structure embedded in FrameEvidence and retains
three seven-slot evidence Vecs. The exact 21 x 24 = 504 reconciliation follows raw allocation
sizes, per-cycle residuals and unchanged capacity logic. No direct archived
`size_of::<FrameEvidence>()` or ABI-layout measurement is claimed. Other normalized stack
representation shifts net to zero requests/peak/end; raw PP counts themselves are not allocation
event counts. The independent report retains those differences rather than asserting identical
backtraces or a controlled performance comparison.

Full tree/state/directory work and one complete Window scene conversion remain charged. The
isolated profile excludes prior live allocations and later cleanup; the complete-cycle profile
includes retained scalar evidence. Neither reports physical copies, allocator metadata, RSS,
complete CPU live set, real GPU memory or timing evidence. Required-adapter regression success
does not change the injected allocation workload's `actual_gpu=false` boundary.

## Repro, gate and retained evidence

The scoped owner repro is
`cargo +1.92 nextest run -p fret-ui --all-targets --locked --offline --test-threads=1 --no-fail-fast`
with the catalog/scroll/publication filter retained in `focused-ui-owner.json`. Full affected
gate commands, environments, original failed Clippy outputs and final receipts are archived with
the two direct prebuilt measurement commands. Cargo runs use one job and the ordinary target.

Read-only console preflight at `2026-10-31T07:22:42.694699+00:00` reports screen locked; no OS
surface is attempted in this unit, and this observation is not a historical failure diagnosis.

Raw receipts, source bodies, selected input/binary hashes, DHAT profiles, independent source and
allocation reviews, and original integration errors are retained in
`evidence/u27-element-catalogs-2026-10-31/raw-validation.zip`. The companion
`archive-integrity.json` records its hash and verifies every archive entry against its size,
digest and original bytes. The unaccepted NodeStore review is context for a separately isolated
follow-on, not a hidden production dependency of this change.

Full UiTree/state/directory validation, mutation-boundary custody, actual native surface
completion, shared-device/atlas/device/producer/in-flight lifetime, full allocation/copy/live-set,
fixed release tuple/five pairs, packaged public native authors and U29 disposition remain open.
