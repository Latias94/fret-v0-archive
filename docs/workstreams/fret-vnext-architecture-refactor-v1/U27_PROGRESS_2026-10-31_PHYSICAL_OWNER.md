# U27: Fixed-topology physical owner installation

Status: Bounded implementation with owner, lifecycle and allocation evidence. U26, U27, U28, U18a, U24a and U29 remain open.

Date: 2026-10-31 (Asia/Shanghai).
Source baseline: `bf22903725630e40af3070cfe000b0f653873312`.
Main planning head before integration: `fe218cb52470700087c09fca14044f2773ff07af`.

## Concrete behavior and admission

A real partial publication can now keep the installed Node slots, ordered child buffers, stable bindings,
base layer and Taffy owner. It independently mounts only the dirty placement and a synthetic Window
scaffold, projects the complete target Frame over the source physical NodeIds, then moves the unique
physical owner after the existing runtime head swap. Dirty Node slots receive new kernels and their
required mount/cache projections; clean kernel Boxes retain their renderer references. Old dirty
kernels move into the old tree's existing deferred cleanup, so ordinary service-backed retirement
cannot traverse the moved clean nodes.

The first admission requires one rebuilt ordinary placement, no new/retired placement or overlay,
unchanged element identities/kinds/ordered children, exact occurrence membership and environment,
and a fixed positive-size enclosing layout with unchanged style and no shrink. The actual complete
source admits only installed Container/Flex/Stack/Text/Pressable owners, a single ordinary base layer,
no detached slots, no active view-cache/prepaint/barrier or unfinished followup, no VirtualList/scroll
or managed resources, and the existing full retained census. Every nonsynthetic source description
is Shared. A new Pressable with a tree-local active descendant uses the detached fallback before its
authored value is consumed. Unsupported topology and kinds use that same already-authored result;
there is no second render or public API.

Preparation borrows the source only. The cold scratch cannot execute phases or own prepared renderer
resources. It receives the source parent's effective inherited typography without remerging preserved
metadata. Source and dirty graphs are validated against real storage, generational bindings and
kernel addresses. Full target directories retain the exact source child Arcs and clean Shared
block/index pins; dirty records/stamps are rekeyed into physical source coordinates. Whole block
payloads, including unindexed retained records, remain audited.

The pending target cannot independently claim complete physical inventory: precommit attribution
composes its exact source owner, dirty scratch, projected Frame, new handler tree and installation
plan. The entire batch is revalidated before its first destructive move. Newly prepared/rebound
handlers use the new publication; source pointer/capture/shortcut/IME and derived snapshots retire
with the old tree. Exact programmatic focus is preserved independently of traversal focusability.

After installation, geometry-dependent phase entry returns `PhysicalWindowLayoutPending` until the
ordinary current-head layout completes successfully. No scratch solver, copied solved stamp or
precommit source mutation supplies geometry authority. Post-move or release panic retains all
remaining owners and the committed new head behind the existing sticky recovery fence. It does not
accept successful retirement, activate sources, restore the source or retry ambiguous cleanup.

## Decisive gates

- Real publication retains every Node/child/Taffy identity and each clean kernel Box. A two-node
  dirty placement constructs exactly three scratch Nodes and no Pending clean kernels.
- Abort and Entity/Resource staleness retain source identity, frame/bounds/caches, focus, pending
  gesture, renderer references and route anchor. The old pending gesture still completes.
- Exact programmatic focus survives; old typed binding and delayed raw Up cannot activate the new
  handler. Fresh Down/Up activates once after the required ordinary layout.
- Two post-first-move panic points and a completed-release-then-panic gate keep the new head, fence
  all later phases and add no cleanup retry. Failed installations keep pending inventory incomplete.
- Equal foreign Shared payloads, replacement child allocations and missing occurrence membership
  reject before a move. Whole-block, malformed graph and stale generation helper negatives remain.
- A same-kind Pressable that becomes Owned follows the existing counted detached path, authors the
  dirty child exactly once, preserves the root render count and advances the actual Window head.

The first compile retained six integration/test type errors, then one draft-borrow ordering error.
After repair, an initial owner run exposed an invalid empty historical-release assumption in an abort
fixture. The fixture now compares the exact pre-prepare release set and call count. These original
failures remain in raw evidence.

Independent protocol review found the newly Owned Pressable fallback defect. Its unchanged runtime
regression failed with `PlacementPlanMismatch` while the other 19 focused tests passed. The pre-take
recursive authored guard repaired it. The final 22 focused tests pass, and an independent follow-up
closes the finding against source hashes and the real red/green receipts. Full default UI all-target
verification passes 1,740 tests, skips only one preexisting manual case, and includes both 20,000-node
small-stack tests. The facade/default probe batch passes 144 tests with four preexisting manual
cases skipped. The heap feature runs 15 tests with five manual cases skipped. The diagnostics
selection passes 1,747 tests, skipping the one existing manual case and the two deep-tree cases
already passed without diagnostics. Strict all-target UI Clippy passes without/with diagnostics;
strict facade/probe Clippy passes with the heap feature. Its original two redundant Option-borrow
lint failures are retained. The local fragment cleanup-only helper is test-only; production uses
only the existing service-backed retired-tree cleanup, without suppressing dead-code warnings.
Layering (105 roles), topology (106 classified packages), ADR numbers/relationships, five workstream
states, 19 skill anchor sets, formatting and whitespace checks pass.

Two required-adapter resource tests pass on Apple M4 / Metal. The native-port fixture explicitly
asserts one physical owner installation, all physical nodes reused and exactly two dirty kernel
replacements. Its five frames contain `(text ops, distinct IDs, live blobs)` samples of `(7, 5, 5)`
then four `(8, 6, 6)` observations; blob references reach zero before the one release acknowledgement.
Its renderer/host hooks do not create an OS surface or submit/present a GPU frame.

## Cost and evidence boundaries

`node_constructions` and `pending_kernel_constructions` count actual detached mount constructors.
`physical_owner_handoffs`, `physical_reused_nodes` and `physical_dirty_kernel_replacements` count
completed physical installation after the head swap, before retirement. A later retirement failure
cannot erase completed work. For N physical records and a D-node dirty placement, this path still
writes N + D + 1 frame records and clones the one Owned synthetic root. It performs full source,
scratch and target validation, inventories and reference/index maintenance. The four ordinary
post-phase full inventories and full layout/prepaint/paint traversal remain. This does not establish
O(dirty) update cost or maintained mutation-boundary proof.

The console preflight at `2026-10-30T20:56:17.299056Z` remains locked. It opens no native surface and
cannot establish the cause of earlier native failures. Required-adapter resource-service checks,
when recorded below, do not imply OS surface, GPU submission/presentation, pixels, release timing,
complete live sets, copied-byte budgets or the five-pair U26 campaign. Single-window DHAT observations
track allocation requests and only allocations first tracked in that interval; they exclude preexisting
live source objects and native/GPU/RSS ownership. No U29 Continue decision follows.

No new cold-author campaign starts in this slice. S2 attempt6 remains immutable behavior PASS /
protocol FAIL / time PASS / overall FAIL; prospective v2 operational-input admission does not reclassify it.

## Exact candidate allocation observation

The prebuilt 1,000-row local profile passes with 4,008 physical records: three scratch Node
constructions, zero Pending kernel constructions, one owner installation, 4,008 reused physical
nodes and two dirty kernel replacements. It constructs three child slices with two elements / 16
logical payload bytes, writes 4,011 frame records and clones only the Owned synthetic root.

The one instrumented interval requests **36,503,934 bytes / 46,913 allocation events**. Its
tracked-only peak/end are 10,216,592 / 7,693,456 bytes. Those last two numbers exclude preexisting
source allocations and are not complete live-memory savings. Normal close and consuming final
exit succeed after the local profiler stops; cleanup is separate correctness evidence.

The exact executable SHA-256 is `73ccb523465792b14b77c8ed3e5f923c6fcf7f6208c2d0cac06fe274615117e1`.
Its profile SHA-256 is `939c3a124c6cd4a77168f30fc89dfbd9100cb4132398d879931bacf772b69887`.
All 402 selected UI/probe source and configuration hashes and the executable hash match before
and after the invocation. The standard DHAT interval includes runtime/input, full inventories,
publication, layout/prepaint/paint, injected submission/presentation/completions and harness work.
This uses the development test profile with DHAT; no elapsed field is a release timing result.

The same binary then completes one existing full-cycle observation at each scale, with all
all-dirty, unchanged, pointer-only, close and final-exit assertions retained. Only local publication
uses physical reuse; the two all-dirty actions record zero physical owner installations.

| Requested rows | Physical records | Local bytes / events | New scratch Nodes | Frame record writes |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 408 | 3,804,198 / 5,437 | 3 | 411 |
| 1,000 | 4,008 | 36,503,934 / 46,913 | 3 | 4,011 |
| 10,000 | 40,008 | 351,054,358 / 460,995 | 3 | 40,011 |

Full-cycle tracked peak is 609,167,079 bytes; after all three consuming final exits and handle
drops, 39,133 bytes / 124 tracked blocks remain. This profile-wide residual is disclosed rather
than characterized as zero leakage or a complete native/GPU live set. Per-frame total allocation
still scales with Window size. An independent source/hash/PP review and a clean current-baseline
comparison are recorded in the raw archive; they do not replace the predeclared five-pair release
campaign or establish maintained mutation-boundary validation.

## Fresh current-baseline comparison

The comparison uses a separate clean checkout of `fe218cb52470700087c09fca14044f2773ff07af`,
including the same service-backed resource retirement already present before this slice. Its
unchanged test creates its own independent exact metadata and prebuilt executable. The dependency
lock, root/package manifests, Rust toolchain, Cargo config and workload version 2 source hashes
match the candidate. The oracle and counter-export changes are explicit candidate files; they do
not change the authored workload. Both baseline invocations retain all 397 selected source/config
hashes, a clean Git status and the same executable hash before/after. The candidate retains 402
selected source/config hashes; all 379 unchanged common files match the baseline.

The baseline binary SHA-256 is `b9d8f39ee8cdcab567d9f09f20480455ed6c19492e97a0a010ebeb07c36dafd6`;
its local profile is `d88f4ebee466362873f6a18d8bd01b3d1e02801a45d9016091000b066d4ddbf6`.
This fresh baseline repeats the historical 1,000-row local total of 67,793,456 bytes / 73,159 events,
so the direct comparison does not rely solely on the older pre-retirement receipt.

| Requested rows | Baseline local bytes / events | Candidate local bytes / events | Byte change |
| ---: | ---: | ---: | ---: |
| 100 | 7,144,872 / 8,198 | 3,804,198 / 5,437 | -46.756247% |
| 1,000 | 67,793,456 / 73,159 | 36,503,934 / 46,913 | -46.154192% |
| 10,000 | 769,499,416 / 721,330 | 351,054,358 / 460,995 | -54.378866% |

The 1,000-row local delta is -31,289,522 requested bytes and -26,246 events. Source and binary
custody match for each distinct executable. Both three-scale runs finish close and consuming
final exit. At every scale, startup/unchanged/pointer-only allocation bytes and events match exactly.
Startup-frame counters start after initial batch publication, so their equality does not cover complete startup allocation.
Create-panel and each all-dirty action add 32 requested bytes with unchanged event counts; the
receipt leaves that low-order difference unassigned rather than hiding it or asserting a causal
field-layout explanation. The 10,000-row all-dirty action still requests 1,116,317,884 bytes. A local
construction reduction therefore does not establish acceptable whole-frame behavior.

These are one instrumented complete cycle per scale and executable, plus one separately started
local-only profile. There are no alternating release repetitions, OS surface/GPU timing samples,
complete live-set/copy measurements or a source-author admission in this receipt. Full phase
inventories, whole directories, default environment and resource correctness continue to be
charged. The U26/U27/U28/U18a/U24a/U29 gates remain open.

## Independent fixed-point attribution

The read-only evidence lane recomputes every local-profile program point: all 612 candidate PPs
sum exactly to the 36,503,934-byte / 46,913-event frame delta and all tracked peak/end fields;
all 611 direct-baseline PPs close to their corresponding frame. It rehashes all selected sources
and verifies the freeze/build/run receipts. Building the baseline later replaces the shared target
path with the baseline executable; the distinct candidate digest remains attested by its before/
after run receipts. Executable bytes are intentionally excluded from the archive, so that pathname
cannot be used as a later claim of candidate binary identity without rebuilding and rehashing.

Residual source-point evidence includes 12,584,320 requested bytes in Taffy anonymous flex-item
construction, 4,259,692 in measure-cache insertion, 5,043,792 in scene recording, and 1,481,200
across seven allocation-bearing whole-owner eligibility walks. These small manual groups retain
explicit PP indices and stacks; they are not a complete exclusive partition. Full target frame
projection requests, repeated maps and derived paint-cache storage remain. The four recorded
phase inventories still visit 16,032 records in each named predicate category; they do not count
every earlier eligibility walk. All 16,012 measure calls and 4,008 prepaint/paint calls remain.

The independent addendum also checks all 21 comparison rows and all 42 underlying frame snapshots,
including exact cumulative/live subtraction, percentages, action coverage, close/final exit and input tuple.
It leaves the +32-byte cause unproven. The direct source tuple and recorded invocation boundaries agree; neither compiler consumption
of every source nor a complete inherited environment is independently attested. The archive
keeps unknown stack locations unknown and distinguishes DHAT requested reallocation counters
from actual copying or memory traffic. The report does not compare instrumented elapsed times.

## Reproduction and retained raw evidence

The [raw-validation receipt](evidence/u27-physical-owner-2026-10-31/README.md) indexes the complete
source snapshots, commands, logs, original failures, reviews, metadata, four standard DHAT
profiles and per-entry hashes. Executable bytes and target directories are excluded. Exact
measurement invocations, cwd and before/after source/binary identity are retained in JSON receipts.

```text
cargo +1.92 nextest run -p fret-ui --all-targets --no-default-features -j1 --locked --offline --no-fail-fast
cargo +1.92 nextest run -p fret-ui --all-targets --features diagnostics -j1 --locked --offline --no-fail-fast -E 'not test(hit_test_handles_deep_trees_on_small_stacks) and not test(remove_and_cleanup_handle_deep_trees_on_small_stacks)'
cargo +1.92 nextest run -p fret-vnext-render-probe -p fret --all-targets -j1 --locked --offline --no-fail-fast
cargo +1.92 nextest run -p fret-vnext-render-probe --all-targets --features heap-profile -j1 --locked --offline --no-fail-fast
```

Run renderer-reference owners with `FRET_TEXT_SYSTEM_FONTS=0` and
`FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES=0`, `--features heap-profile --run-ignored only`, and
`-E 'test(resource_retirement_tests)'`. The probe's two ignored workload tests provide separate
single-local and three-scale allocation observations; do not present their DHAT elapsed values
as performance timings. Each raw run receipt identifies the exact prebuilt invocation used here.

This slice does not run the full workspace batch. The earlier consumer batch's three unchanged
README-policy failures remain recorded in the resource-retirement receipt. No push, PR, new
public compatibility path or cold-author verdict is part of this change.
