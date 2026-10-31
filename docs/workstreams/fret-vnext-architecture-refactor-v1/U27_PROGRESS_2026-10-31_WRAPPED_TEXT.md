# U27: Cache-bound wrapped Text measurement inputs

Status: Bounded implementation with final correctness, source/custody and allocation evidence.
U26, U27, U28, U18a, U24a and U29 remain open.

Date: 2026-10-31 (Asia/Shanghai).
Baseline: `269cc27ee38b749ace5efc6bffec47f831db654b`.

## Rejected experiment and preserved counterexample

The initial experiment suppressed unconditional wrapped-Text dirtying whenever the current
published Frame had the narrow immutable-data seal. Its local 1,000-row observation reduced
performed measurements from 16,012 to six, but that predicate was insufficient.

An independent source review identified scale as a measurement input outside Taffy's retained
per-node constraint key. The first regression fixture used an unsupported auto-height dirty
placement and failed physical admission before reaching its geometry assertion. After correcting
that fixture, five geometry tests passed, but its scale case still changed physical constraints.
Neither result was reported as a reproduced scale defect.

The final discriminating fixture uses fill/fraction dimensions so inverse logical-size and scale
changes preserve physical available dimensions. A real fixed-topology sibling update moves the
same clean Node and Taffy storage into the new publication. Before its first Layout, the clean
leaf remains layout-clean and the new Frame is sealed. At scale two, before paint can request
repair, the initial experiment reserves **16 logical pixels** for the clean wrapped text while
the independently rebuilt detached oracle reserves **64**. Four other geometry tests pass.
This is a real runtime rejection of the first optimization; its cost result is not an accepted
implementation result. Original errors, positive runs and failing output remain in the receipt.

## Replacement and ownership boundary

The retained `NodeContext` now owns a private optional text measurement-input fingerprint beside
its actual Taffy node. The key moves with the physical layout engine and disappears when that
node is removed. Changed or missing input invalidates that measured node and solved ancestors
before a caller can reuse the cache; a key written before a solve cannot authenticate old
cached measurements. Independent
`UiTree::measure_in` calls cannot manufacture this Taffy-cache association.

Only plain `Text` with `Word` wrapping, `Clip` overflow, `Start` alignment, no ink padding and a
fresh exact published Frame data proof outside active interactive resize can supply a key.
The existing fingerprint covers text,
resolved/inherited style, scale and captured environment/font identity. Missing, changed,
unsupported, legacy and unproven input keeps measured-node dirtying. Ordinary layout-dirty,
style, measured-context, child and min-content invalidation still executes. Interactive-resize
wrapped invalidation and paint-driven height repair remain unchanged. Taffy's existing
known/available-space cache handles width; the new key does not pin or bypass geometry.

This is cache invalidation, not a new geometry solver or authority. Existing scope/head,
environment, pending-installation/fresh-geometry, retention and lifecycle gates remain. The
generic measurement cache and prepared-text cache retain their original owners and rules.
`TextService` exposes no live metric-generation query: silent service/font mutation without
the existing Resource/owner signal is not certified. The deterministic injected workload uses
one stable service environment; proper scoped changes still reject stale phases and republish.

The first keyed draft passed 58 focused and 1,750 default UI tests, but independent review
identified two additional gaps. An unkeyed cached-flow resize could refill Taffy under scale B
while retaining the old scale-A label; later physical handoff back to A would compare equal.
The active-resize width-bucketing policy was also absent from that label. The repair revokes the
key in generic measured-node invalidation, registers a new key only after invalidating, and
retains unconditional revalidation throughout active resize. The fixture now advances real
Application frames, and a new A-to-B-to-handoff-to-A regression and real engine-cache refill
test exercise that lifetime. Independent source follow-up closes both findings. The initial
round-trip run painted at B, legitimately dirtied Layout, and failed its clean-source precondition;
the corrected case checks B before paint. Both default and explicit 32px-bucket variants now pass.

## Executed correctness gates

The initial keyed replacement passes 58 focused UI tests. These include the previously failing scale
counterexample, the original numerical geometry/chrome differential, actual repeated local
publication `0 -> 1 -> 2 -> 2`, clean-sibling measurement preservation, dirty text/style updates,
width changes crossing line boundaries, Theme/font Resource provision and equal-value slot
replacement, and paint preparation that must dirty Layout when wrapped height grows.

The numerical fixture uses two independent Applications and real physical versus detached
publication transactions. It compares eight node bounds and ordered quad/text/clip recording,
checks prepared width/height and inherited size, authenticates resource IDs within each service
namespace and closes both Windows with no live text blobs. It uses a deterministic fake text
service, not a font shaper or GPU pixel oracle. Existing real text-layout/cache, inherited
features/axes, resize and stale-environment tests supply additional focused gates.

The final repaired default all-target UI suite passes 1,753 tests, with one existing manual
case skipped. Both 20,000-node stack tests execute. Diagnostics all-target UI passes 1,760 tests with three skips: the manual case and the two
previously executed deep tests. Facade/heap-probe passes 144 with five existing manual skips.
Strict default/diagnostics UI and facade/heap-probe Clippy, final formatting, layering
(105 roles), topology (106 packages), ADR, five workstreams and 19 skill anchor sets pass.
The complete workspace is not rerun; prior unrelated README-policy failures retain their own
receipts. No native surface or GPU timing result is asserted.

## Exact local allocation observation

Final direct prebuilt confirmation after both review fixes reproduces the following local
allocation and work totals. The earlier intermediate profile remains separately archived.
The existing workload version two, inputs, event/render assertions and profiler boundary are
unchanged. The Cargo compiler-artifact metadata identifies executable SHA-256
`edad48f6ef5e7885cc0352dd51b1b67761821bf06855acb8bb3c71e2f30c11de`.
All 430 UI/facade/probe source/config/lock entries and that executable hash remain equal before
and after each direct prebuilt run, with full per-file observed hashes in all four custody
records. The old baseline remains the separately archived exact
sealed-Frame receipt; the shared target path is not evidence of the old executable's identity.

| One warmed local update, 1,000 requested rows | Sealed-Frame baseline | Replacement |
| --- | ---: | ---: |
| Actual physical records | 4,008 | 4,008 |
| Performed measurements | 16,012 | 6 |
| Requested allocation bytes | 36,503,878 | 17,175,510 |
| Allocation events | 46,911 | 4,845 |
| Tracked peak bytes | 10,216,592 | 7,878,984 |
| Tracked end bytes | 7,693,456 | 5,355,848 |

The replacement constructs the same three scratch Nodes, reuses all 4,008 physical Nodes,
replaces two dirty kernels and writes 4,011 frame records. Its four normal-phase inventories use
the exact Frame proof while still visiting 16,032 tree nodes. Layout performs five nodes;
prepaint and paint still visit all 4,008. Only the measurement counters change in that class.
Close and explicit final exit pass after the profiler stops and are separate correctness evidence.

These process-wide requested allocation observations include injected backend/harness work and
reallocation requests. The warmed source and its prior live allocations are untracked. They do
not measure copied bytes, exclusive owners, complete live set, allocator metadata, RSS,
observer overhead or release timing. The private Taffy context also grows; startup/all-dirty
and complete-cycle cost must be reported, rather than extrapolated from the local window.

## Held-out scales and whole-cycle costs

The same exact prebuilt executable completes the existing 100/1,000/10,000-row cycles once per
scale, with source/executable hashes still equal afterward. These use the existing frozen
workload's startup, create-panel, local-update, two all-dirty updates, unchanged, pointer-only,
consuming close and final-exit sequence. All three lifecycles pass. The reference is the archived
same-machine sealed-Frame measurement, not a newly rerun release/timing pair.

| Requested rows | Local bytes before / after | Events before / after | Measurements before / after |
| ---: | ---: | ---: | ---: |
| 100 | 3,804,142 / 1,991,038 | 5,435 / 1,185 | 1,612 / 6 |
| 1,000 | 36,503,878 / 17,175,510 | 46,911 / 4,845 | 16,012 / 6 |
| 10,000 | 351,054,302 / 155,221,910 | 460,993 / 40,908 | 160,012 / 6 |

Unchanged and pointer-only allocation requests/events are identical at all three scales.
Startup requests grow by 27,776 / 457,856 / 3,669,120 bytes. Create-panel and each all-dirty
action grow by 28,672 / 458,752 / 3,670,016 bytes; their event and measurement counts stay equal.
These costs are retained rather than hidden behind the local-update improvement.

Across the complete profiled process, requested bytes/events change from
5,392,909,841 / 4,835,511 to 5,192,565,737 / 4,369,110: -200,344,104 bytes and -466,401 events.
The tracked global peak **increases** from 609,168,455 to 611,004,327 bytes (+1,835,872).
The tracked ending residual remains 40,477 bytes / 124 blocks. Peak/residual include retained
scalar evidence and harness ownership; they are not exclusive Fret budgets or RSS. The original
warmed local profile excludes source allocations, whereas this complete process tracks its
startup too. Comparing those two peaks as one live-set scope would be invalid.

The independent intermediate-profile review sums all 562 local and 1,444 full-cycle program
points and closes every frame/cycle arithmetic and structural comparison. Final confirmation
compares every normalized full string-stack group against that reviewed intermediate profile;
allocated, global-peak and end bytes/events are identical in every group. All 21 frame structural,
allocation-request and current-live fields remain equal. Only fourteen cumulative high-water
scalars differ: after the 1,000-row second all-dirty frame, running peak bytes rise by 32 and
blocks fall by one; these propagate into later running-max snapshots. The overall 10,000-row
peak is unchanged. The original stricter evidence-equality check failed before this explicit
narrowing, and that difference is retained rather than called identical.

The stack accounting attributes local gross removed/reduced requests of 19,331,952 bytes to
Taffy flex/grid and UI measurement-map work, offset by 3,584 additional bytes in the NodeContext
sparse table, for the net -19,328,368. Across the complete process the context-table family adds
16,640,512 requested bytes with no new events. Active context residency grows by
14,336 / 229,376 / 1,835,008 bytes at the three scales and persists through unchanged/pointer
frames before close. The final global peak increase reconciles to 1,835,008 bytes of main context
table, 896 bytes of initialization table and -32 bytes in other live stack groups. Exact ABI
size and CPU cost of fingerprint calculation are not separately measured.

None of these
instrumented development-profile observations supplies diagnostics-off release timing,
complete live-set/copy attribution, a GPU frame, or the U27/U29 admission budget.

## Receipt and remaining work

The [raw validation receipt](evidence/u27-wrapped-text-2026-10-31/README.md) preserves the
rejected experiment, original fixture/CLI failures, both reviews, intermediate and final profiles,
exact source bodies, all recorded commands, complete output and per-file custody. The two-variant
search stops at its fixed iteration cap; final safety repair and confirmation do not restart it.

Tree/state/catalog scans, full construction and target directories, whole-window prepaint/paint,
unsupported dynamic shapes and all-dirty cost remain. This bounded improvement does not close
maintained whole-product validation, locality/resource budgets, actual-host mixed input, full
memory/copy/live-set, five paired diagnostics-off release measurements, U18a/U24a or U29.
The latest sanitized console preflight remains locked; no surface attempt or historical-cause
claim is made from that observation.
