# U27: Unique kernel custody for preserved shared descriptions

Status: Implementation and validation in progress; U27 remains open.

Started: 2026-10-30. Follow-up verification continues on 2026-10-31 (Asia/Shanghai).

Baseline: `a87c5b0f74b71b352817adb8075af50afc2774f2`.

This slice extends the existing immutable-description path of a partial placement publication.
It avoids constructing a throwaway full mutable kernel for each eligible clean description.
It still constructs a new UiTree, Node slots, topology, layout state and whole directories, and
retains all stable-phase inventories. It introduces no ordinary public authoring noun.

## Ownership boundary

The element-kernel storage distinguishes an installed unique Box from identity-only Pending.
Pending is an inhabited state, not a missing kernel. Identity, debug naming and closed-data
inventory remain readable; execution, behavior queries and the two direct platform-text-input
routes require an installed kernel. Pending cleanup owns no renderer resources.

Capture considers a Pending target only when both the immutable description and its actual
source kernel qualify. The latter uses a closed Container/Flex/Stack/Text/Pressable whitelist,
empty legacy typed locals and concrete resource checks. Warm Text caches and deferred blobs can
remain in their original Box. SVG, hosted canvas, scroll/managed/transform resource owners are
excluded. Failed source eligibility keeps the shared description but creates a fresh installed
kernel; it does not clone the immutable payload or rerender the View.

Source NodeIds and original data pins are temporary publication coordinates, outside the shared
blocks. Precommit preparation checks Window/scope, exact publication pair, preserved occurrence
and binding, source/target reverse directories, attachment, identical shared block/index and
environment. It rejects duplicate sources/targets and every unplanned Pending. Its extra complete
Pending-coverage traversal is preparation work, separate from the retained-field inventories.
Sharing admission excludes VirtualList subtrees; their existing row handoff remains separate.

The runtime still validates current head and authoring/dependency revisions before the swap.
Before that swap, plans and candidates never acquire source kernel custody. After it, the normal
retirement seam validates the entire local batch, moves each same Box into its resource-free
Pending target and leaves the old source kernel empty. The move invokes no user code, resource
cleanup or allocation. Old retirement follows before subscription activation and normal target
phase admission. Postcommit failures retain remaining source custody and use the existing
forward-recovery fence; they cannot restore an old executable head.

New Node geometry, bounds/measurement caches, layout products, interaction and handler bindings
are independent. Text caches still validate their existing content/style/environment/width keys;
warm blobs do not justify reusing old geometry or accepting an old queued event. This change is
limited to ordinary partial publication, not initial/general/full-root kernel transfer.

## Validation and measurement boundaries

The first 13 local helper tests pass. An additional source-only eligibility/stale-generation
regression and the existing publication-composition suite pass together: 75 tests. The two
existing candidate abort/staleness custody tests also pass after restricting their direct detached
phase to the freshly authored subtree. They retain all independent candidate/current resource,
delayed-input and cleanup assertions. Preserved Pending kernels are not executed to make that
fixture pass.

Those candidate tests explicitly clean prepared resources before dropping/rejecting the candidate.
Neither they nor moving a unique Box establishes automatic TextService release on publication
Drop, close, fatal recovery, renderer rebind or final service destruction. Those complete resource
and actual-host obligations remain open. Independent helper, production-call-chain and final test/hook reviews found no confirmed
local must-fix. Actual owner results and the bounded mutation are recorded below.

Allocation evidence must include the source-pin vector, batch plan, two deduplication sets,
revalidation/coverage traversals and any larger Node slots, as well as the removed kernel Boxes.
Build-specific Node and ElementKernelState sizes are exported through existing hidden storage
observations. The measurement-only baseline probe lives in a separate detached checkout; it is
not a new supported API or part of the production patch.

No timing, complete live-set, copied-byte, actual-GPU performance, physical-Node locality,
mutation-boundary proof replacement or U26/U27/U29 completion follows from this slice.

The integrated owner run passes 20 tests: 15 local eligibility/transfer tests and five publication
custody tests. A new real partial commit preserves the original Text Box and painted blob while
keeping fresh geometry/measure state; old typed handlers reject and a delayed raw Up does not
reuse old pointer capture. Fresh Down/Up still activates the new handler. A valid-plan control
and four adversarial variants reject a different shared block, wrong preserved occurrence,
duplicate source and missing Pending coverage without changing source custody. Existing tests
continue to cover candidate discard and Entity/Resource staleness.

A test-only thread-local RAII marker rejects apply after the real head swap, without itself
changing runtime state. The new head remains committed with Pending nodes. Actual phase entry
rejects Layout/Paint/Dispatch/PlatformTextInput with the exact retirement restart reason before
its closure runs; ordinary layout/paint/input/platform queries also reject without preparing or
releasing text. The fault deliberately retains retired custody for forward recovery, so this is
not an exit-resource-release proof. Its hook is absent from non-test UI builds.

A controlled mutation replaces the move with a fresh kernel constructor. The real commit test
fails at the original-Box-address assertion (nextest exit 100); the driver restores only its own
exact snapshot, verified by SHA-256. After restoration, all 20 owner cases pass, including an
exact Window/source retirement-reason assertion. The initial two E0505 errors in test call
argument ordering are retained in raw evidence; converting candidate to parts before moving the
draft resolves the borrow and does not change production authority.

The complete diagnostics-off UI library run passes 1,634 tests with the existing one manual case
ignored. Its two 20,000-node small-stack tests pass. They are not rerun in the diagnostics pass;
that selection is disclosed separately rather than described as an unfiltered diagnostics suite.

The diagnostics selection passes 1,641 tests and skips only those two already-passed deep-tree
cases plus the preexisting manual case. Strict all-target UI Clippy passes without/with diagnostics.
The first strict lint run rejected a copied test-only text-blob vector; the final test borrows the
existing slice. Repository skill anchors, layering, topology, ADR graph and workstream checks pass.
The system Python lacks tomllib; both original failures are retained, and the unchanged checks
succeed using the already-installed Python 3.13.

A separate read-only native/renderer retirement intake identifies a preexisting release gap:
successful publication replacement drops unselected dirty kernels without borrowing UiServices.
TextSystem's released-entry LRU only bounds already-released entries; it cannot reclaim abandoned
positive-reference blobs. Repeated same-key prepare can hide refcount imbalance behind one ID,
and distinct dirty keys can grow retained blob storage until renderer destruction or a global
font-cache reset. Native surface rebind keeps that renderer; normal target destruction eventually
drops it. This slice neither adds a selected-kernel acquisition nor fixes that broader release
protocol. Explicit service-backed cleanup at publication/close owners is the next bounded repair;
no automatic cleanup or long-session memory budget is accepted here.

## Initial allocation rejection and bounded correction

The first attested 1,000-row run is a cost regression: 664,675,624 requested bytes / 232,979 events
at the same 4,008 records. All 615 program points close exactly to its frame delta. Four dominant
points request 596,485,008 bytes in repeated child-edge reachability searches. The handoff had
called the ordinary attachment query independently for every source and target; that query
finds a layer root through a whole-child traversal, producing quadratic batch work.

That first run, its 48-file source snapshot, exact binary/source custody and complete profile
remain independently preserved. It is not replaced by a successful run or excluded as harness
noise. The bounded correction computes authoritative attachment once per source/target tree,
using layer roots and forward child edges with fallibly reserved sets/stacks, then performs point
lookups in the pair loop. Nodes are marked before pushing, so cycles/repeated edges terminate
without repeated visits. Hidden layers remain attached; a parent pointer without a child edge
cannot establish attachment. The ordinary tree query and existing phase inventories are unchanged.
Both new complete traversals and their scratch storage remain charged to preparation.

After this correction, the 21 local/custody owners and 87 diagnostics-enabled adjacent
publication/composition/environment cases pass; strict all-target UI Clippy passes in both modes.
The earlier unfiltered/selected large suites precede this final bounded change and remain dated
as such, rather than being relabeled as unfiltered runs of the corrected binary.

## Corrected single-update observation

The corrected prebuilt run requests **67,793,456 bytes / 73,159 allocation events** for one warmed
1,000-row local update, with 4,008 mounted records. The preceding shared-description observation
is 71,085,504 / 77,156: a reduction of 3,292,048 requested bytes (4.631110%) and 3,997 events.
All 611 program points sum exactly to the corrected frame delta. The unchanged version 2 workload,
Cargo.lock, root Cargo.toml, toolchain and Cargo configuration match the archived comparison inputs.
This is a single instrumented allocation-window comparison, not a timing or release campaign.

The exact prebuilt executable SHA-256 is
`c8088a95f8250072ecd1ed7ed05e3370d51c27d717aec5bc90ffd280d8f16a67`;
the profile is `d9790e09d6f2c26b0ad58a9ef792116aa5ac2ee30a8eeebe75a47c6af5ccc84d`.
All 48 selected source/config hashes and the executable hash agree before/after invocation.
The actual non-test UI dependency reports Node=384 and ElementKernelState=992 bytes. The separate
measurement-only baseline checkout reports Node=376 and ElementKernelState=992. Node therefore
adds eight inline bytes in these builds; the production representation does not inline a full kernel.

Tracked-only profile peak/end are 23,347,016 / 20,823,880 bytes. Source kernels and their warmed
resources existed before profiling and remain untracked after their move. These numbers cannot
be presented as complete live-memory savings. New UiTree/Node/Taffy/geometry, all 4,008 frame
writes and child slices, four full retained inventories and full layout/measure/paint work remain.
Close and final exit succeed after the local profiler stops and are separate correctness evidence.

The final corrected facade and heap-probe run passes 106 cases (91 + 15), with only the probe's
three existing manual tests skipped. Strict all-target facade/probe Clippy passes; the probe's
single optional heap feature is enabled. The separate default and heap suites each passed 15
before the attachment correction. No native surface is attempted after the latest console
preflight still reports locked at 2026-10-30T15:49:50Z; that observation is not asserted to be the
sole cause of every historical native failure.

## Three-scale follow-up

The existing full-cycle ignored test passes at all three scales, including normal close/final
exit. It reuses the same prebuilt metadata; the post-run executable/source custody check matches.
The frame allocation window is unchanged and includes injected-backend/harness work.

| Requested rows | Mounted records | Old local bytes / events | Corrected local bytes / events | Local byte change |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 408 | 7,487,544 / 8,595 | 7,144,872 / 8,198 | -4.576561% |
| 1,000 | 4,008 | 71,085,504 / 77,156 | 67,793,456 / 73,159 | -4.631110% |
| 10,000 | 40,008 | 802,576,040 / 761,327 | 769,499,416 / 721,330 | -4.121307% |

Whole-update cost is retained: the first all-dirty action adds 8,168 / 65,512 / 1,048,552 requested
bytes across these scales (about 0.079466% / 0.067913% / 0.094018%), with unchanged event counts.
Create-panel has the same byte deltas. Unchanged and pointer-only action bytes/events are identical
to the preceding shared-description receipt. The 10,000-row second all-dirty action has a separate
-758-byte/-3-event remainder relative to that simple Node-growth delta; it remains unassigned.
Initial batch publication still occurs before the startup-frame observation. These single runs
admit no small/all-dirty timing budget, complete live-set budget or U26/U27/U29 gate.

## Independent fixed-point attribution

Independent arithmetic checks every OLD/initial-negative/final PP sum, profile/source/binary
custody, mutually exclusive selected groups and the explicit unassigned remainder. No generic
stack classifier or Rust parser is used; the retained arithmetic script operates on manually
inspected fixed PP selections.

| Disjoint allocation site | Shared-description bytes / events | Corrected bytes / events |
| --- | ---: | ---: |
| ElementKernelState Boxes | 3,975,936 / 4,008 | 2,976 / 3 |
| Candidate Node slots | 3,144,576 / 12 | 3,210,088 / 12 |
| Source coordinates | 0 / 0 | 96,120 / 1 |
| Transfer plans | 0 / 0 | 128,160 / 1 |
| Two source/target dedup sets | 0 / 0 | 147,472 / 2 |
| Two attachment sets/stacks | 0 / 0 | 211,600 / 4 |
| All other PP requests, unassigned here | 63,964,992 / 73,136 | 63,997,040 / 73,136 |
| **All requests** | **71,085,504 / 77,156** | **67,793,456 / 73,159** |

The three remaining kernel allocations are the synthetic root and two dirty authored kernels.
The 4,005 preserved source Boxes move rather than being newly allocated. New handoff structures
cost 583,352 bytes / eight events; candidate Node growth costs 65,512 cumulative requested bytes,
including buffer growth. The 32,048-byte remainder remains explicitly unassigned. These disjoint
numbers sum exactly to the net reduction; no historical allocation proportion is reused.
The initial-negative/final reconciliation includes eight attachment PP totaling 597,093,768
bytes / 159,824 events, rather than attributing the entire correction to only its four top points.

The [raw receipt](evidence/u27-kernel-custody-2026-10-31/README.md) retains all source tuples,
profiles, fixed arithmetic, reviews, failures, controlled mutation/restoration and final checks.
