# U27: Maintained immutable Frame data classification

Status: Bounded implementation with owner, lifecycle, geometry and allocation evidence.
U26, U27, U28, U18a, U24a and U29 remain open.

Date: 2026-10-31 (Asia/Shanghai).
Production source baseline: `35b67f8ad3b6b6159559eddcb65e62bab504aa24`.
Documentation integration base: `ec9f4ec91a`.

## Preserved outcomes and exact admission

The current Frame now has a private owner containing both its actual data and its classification
state. Immutable readers use `Deref`; mutable readers must call `staging_mut`, which revokes the
seal before exposing any field. No mutable dereference or caller-supplied successful seal exists.
Default and raw-data reconstruction start unproven. The owner moves its data and seal together;
the non-Clone, non-Copy `FrameDataProof` is a temporary immutable borrow, recreated after a move.
An equal-shaped foreign owner cannot substitute for the exact borrowed owner.

The first admission requires a captured immutable environment, exactly one Owned synthetic Window
Stack scaffold and otherwise only immutable Shared Container/Flex/Stack/Text/Pressable records.
Pressable active descendants remain excluded. A separate closed stable-classification predicate
does not automatically grow when general description sharing grows. Every Shared index and every
record in each retained block, including unindexed tails, participates before the original three
legacy-binding, static-pointer and code-free predicates establish a seal. New retained owner and
record fields require exhaustive classification. A panic leaves the prior seal revoked.

Other Owned records, Scroll/VirtualList handles and overlays remain unproven and execute their
original full audit. In particular, existing Scroll `RefCell` borrow conflicts can change the
original classifier without a Frame mutable borrow; this slice does not cache those answers.
Conservative ineligibility uses the same authored result and original fallback disposition.
Actual faults keep their existing panic and custody behavior.

Final detached-product construction attempts sealing only after all Frame mounting/projection is
complete. Physical projection creates a new unproven owner and final sealing classifies that exact
target. Whole publication moves carry the owner without duplicating runtime authority. Virtual-row
extraction revokes before removing records/directories/stamps; reattachment keeps its existing
target-frame compatibility checks and does not import old Frame records into the new product.

## Normal phase substitution and retained authority

Only the separately named normal-phase inventory can use an exact Frame proof after the existing
tree predicate succeeds. It skips only the three unchanged Frame predicates. The default inventory
continues to execute real full classification for existing constructor, attribution and physical
composite paths and remains available to diagnostics and lifecycle owners. Existing retirement,
Extension, close, recovery and destruction obligations are unchanged.

UiTree, element-state, placement/authoring catalogs, interaction targets, virtual products and
other retained fields still execute their original checks. Runtime scope/head/environment and
physical installation/fresh-geometry admission remain before execution. A data proof grants no
Window, head, occurrence, membership, geometry, cleanup or code-retention authority. Captured
primary phase faults are still recorded before inventory; incomplete retention and original
panic propagation retain their order. A sealed pending physical Frame cannot make its combined
product independently complete.

Instrumentation separates actual normal-phase `frame_data_proof_uses`, entered full-audit paths,
and real per-predicate record visits from one-time seal attempts/successes and stable/full
constructor predicate visits. An early rejection preserves later zero counts. No hidden debug
cross-check is reported as skipped work. The probe exports every new scalar; these counters do
not count every directory/index/nested-field operation, allocator request or byte copy.

## Verification and limits

The first draft compilation preserves four errors: two mechanical mutable-gate substitutions on
an unrelated View named `source`, and two publication-test reads of a parent-private revision.
Those are repaired. The initial invocation also omitted the shared target override; all subsequent
recorded validation uses the existing main target and one Cargo job. Original visible tool output
is retained, with no claim that the failed invocation ran tests.

The first focused run passes eight tests, including the five new owner/publication tests and the
existing default-environment phase regression. The first default UI all-target run passes 1,745
tests before geometry registration; the final integrated run passes 1,746, with one pre-existing
manual case skipped. Both 20,000-node small-stack tests execute in the default runs.
Strict default all-target UI Clippy passes. Independent owner and phase/accounting reviews find
no required source fix against the same 24-file snapshot. Later geometry registration changes
one reviewed test file; production hashes remain unchanged.

The separately reviewed geometry differential regression executes successfully after integration.
Two independent Applications publish the same fixed eight-node shape through actual physical
handoff and the original detached path. Warm source layout/paint precedes revisions `0 -> 1 -> 2
-> 2`. It compares eight role-based bounds and ordered quad/text/clip operations, with explicit
padding, background, clip, radius and inherited-foreground expectations. It authenticates resource
handles in each service namespace and shuts both Windows down with no live text references.
This proves the specified geometry/chrome sequence; it does not compare rendered GPU pixels or
independently extend every clean-blob identity/immediate-retirement assertion across all commits.

Diagnostics verification passes 1,753 tests with three skips: the manual case and the two deep
trees already executed in the default suite. The facade/probe heap-enabled all-target batch
passes 144 tests with five manual cases skipped. Both required-adapter resource tests pass on
Apple M4 / Metal, balance duplicate and distinct text owners through replacement/close, and reach
zero blobs before release acknowledgement. These resource fixtures create no OS surface and
submit/present no GPU frame. Strict diagnostics UI and facade/heap-probe all-target Clippy pass.
Layering (105 roles), topology (106 packages), ADR, five workstream states and 19 skill anchor sets
pass. The original duplicated-nextest-option and Python-without-tomllib failures remain recorded;
explicit Python 3.13 passes the latter gate. Final integrated default/diagnostics UI and
facade/heap-probe strict lint, formatting and source-hash checks pass. The workspace-wide suite is
not rerun; previous unrelated README-policy failures remain in their original receipt.

## Bounded allocation and work observation

The prebuilt 1,000-row local observation passes with 4,008 physical records, unchanged real
three-Node scratch construction, 4,008 reused physical Nodes, two dirty kernel replacements and
4,011 record-directory writes. Its four post-phase inventories use exact Frame proofs and visit
zero records in each of the three Frame predicate categories. They still visit 16,032 tree nodes.
Construction attempts one successful seal, visiting 4,008 records in stable eligibility and each
original predicate. Full source/staged/target inventories remain additional work.

It requests **36,503,878 bytes / 46,911 events**, compared with the prior committed physical-owner
receipt's 36,503,934 / 46,913. The difference is only 56 requested bytes and two events. Tracked
peak/end remain 10,216,592 / 7,693,456 bytes and exclude the preexisting source. Reduced repeated
classification therefore does not establish a material heap reduction, complete live set or timing
improvement. The original all-dirty/unchanged/pointer assertions and consuming close/final exit
continue after the isolated profiler stops.

The same exact binary completes one complete cycle per existing scale:

| Requested rows | Physical records | Local bytes / events | Phase proof uses | Each phase Frame predicate visits |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 408 | 3,804,142 / 5,435 | 4 | 0 |
| 1,000 | 4,008 | 36,503,878 / 46,911 | 4 | 0 |
| 10,000 | 40,008 | 351,054,302 / 460,993 | 4 | 0 |

All three consuming closes/final exits pass. Full-cycle tracked peak is 609,168,455 bytes and its
final residual is 40,477 bytes / 124 blocks; these are not zero leakage or complete native/GPU
memory claims. The 10,000-row all-dirty frame still requests 1,116,317,828 bytes. Whole target
directories, full source/staged/target attribution, UiTree/element-state/catalog inventories,
ordinary measure/prepaint/paint, and unsupported fallback costs remain.

Candidate executable SHA-256 is
`7aaa7eb940756e6234ba5d2474e885dda92492bf8c70f3ab429671023b39f611`.
All 430 selected UI/facade/probe Rust and configuration file hashes and that executable match
before/after both invocations. Every one of the prior physical receipt's 402 selected source/config
hashes matches committed `35b67f8ad3`; the new documentation base changes no production source.
Workload version 2, lock, toolchain, manifests and Cargo configuration remain unchanged. The
shared target pathname can later be overwritten, so only the captured identity receipts attest
this executable.

Independent analysis closes 233 checks without mismatch: all 611 candidate/612 baseline isolated
program points and 1,444/1,441 complete-cycle points sum to the raw console totals and tracked heap
fields. All 21 before/after frame deltas are independently recomputed. Their existing non-timing
structure, Node work, construction, storage, render/authoring and lifecycle values match exactly,
apart from the three intentionally replaced phase Frame-visit fields and eight new counters.
Across those rows there are 69 actual proof uses, zero full fallbacks and zero incomplete results;
the 1,021,728 tree visits remain. Exported constructor counters count 12 successful seals and
177,696 records in each category; initial publication precedes the observed startup frame and its
unreported seal cost is not inferred to be zero.

The complete three-scale profile requests **5,392,909,841 bytes / 4,835,511 events**, versus
5,392,909,517 / 4,835,550: **+324 bytes / -39 events**. Peak increases by 1,376 bytes; residual
increases by 1,344 bytes with unchanged block counts. Raw allocation points attribute the residual
increase to the three retained seven-slot measurement snapshot buffers: their requests rise from
29,400 to 30,744 bytes, closing `3 * 7 * 64`. This is allocation-site and capacity evidence, not a
claim derived solely from adding the scalar fields. The other residual groups remain 9,733 bytes
in 121 blocks. A further 32 peak bytes are localized to the initial-publication allocation group;
the internal type/layout cause remains unassigned.

The local 56-byte difference also closes through finite disjoint raw stacks: code-free block
classification requests -132 bytes / -3 events, stable eligibility adds 44 / 1, and two sibling
transaction allocations each add 16 bytes without another event. These stacks identify the actual
small changes without claiming a field-layout explanation or a complete work-cost partition.
All observations are single instrumented development-test runs; elapsed values are not used as
release timing, and this slice does not satisfy five paired release runs or U27 cost budgets.

The [immutable raw receipt](evidence/u27-sealed-frame-2026-10-31/README.md) preserves exact final
changed-source bodies, manifests, commands and original failures, both reviews, geometry review,
raw profiles and before/after source/binary identities, prior physical-baseline records and the
independent arithmetic/custody analysis. It excludes executables and build directories. All ZIP
entries are verified individually against their source bytes and recorded digests.

The read-only console preflight at `2026-10-31T00:33:03.382034Z` reports locked. No OS surface is
attempted in this slice, and that state does not establish the sole cause of earlier failures.
The accepted v2 S2 source trial remains separate from package/native/GPU/performance evidence.
The five-pair release campaign, complete allocation/copy/live sets and U29 disposition stay open.
