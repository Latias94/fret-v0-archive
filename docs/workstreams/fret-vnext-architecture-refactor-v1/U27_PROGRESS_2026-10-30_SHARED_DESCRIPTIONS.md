# U27 first production shared descriptions — 2026-10-30

Status: first production description sharing, owner checks and bounded allocation observations executed; full U27 remains open.
This is a bounded production slice, not U27 completion or a supported public authoring release.
New mutable-kernel/topology construction and full inventories remain outside this slice.

## Source and evidence identity

- Producer base: `6d65689a575eed938e040256fa4413297027ce94`.
- Producer patch: `/tmp/fret-u27-shared-description-production.patch`.
- Producer patch SHA256: `65e2ee217c85bc3bea3afff56f22fe5b68ebf12102c1a7a2114473ede4ca3c33`.
- Main integration includes subsequent compiler and fixture corrections; the producer hash is not the final source hash.
- Measurement source: `34893e4816` plus the exact retained UI/probe source patch and two new private modules; 42 source/config files are verified before and after the profile.
- Validation root: `/var/folders/tg/q14b6w8d35d06hr_g4n7t8vw0000gp/T/fret-u27-shared-description-validation-20261030-sxmtvgjz`.
- Final source/validation identity and archive hashes belong to [the immutable receipt](evidence/u27-shared-descriptions-2026-10-30/README.md).

## Production behavior

`FrameElementRecordStore` remains the sole node-to-record authority, with its existing reverse element index.
Each slot owns a boxed record or an Arc-backed immutable placement block plus a record index.
Replacement/removal preserve reverse bindings and duplicate element lookup still fails closed.
Shared mutation and implicit conversion to owned data are explicit invariant failures; there is no COW path.

Eligibility is limited to Container, Flex, Stack, Text and Pressable with no raw active-descendant NodeId.
Admission additionally requires exact ViewPlacement occurrence membership and a supported ancestor chain.
An Entity rendered twice has distinct occurrence blocks; Entity identity alone does not identify a block.
Synthetic roots, unsupported/missing-membership paths and VirtualList mutable row paths remain owned.
Sealing follows detached mounting; fresh eligible records move into blocks and existing shared records retain identity.

Clean shell capture carries data handles and an exact preserved-parent description proof.
Clean mount consumes that representation directly, without recreating owned AnyElement/props descriptions.
The narrow path still establishes new product-local nodes, kernel/state, children, gates and accessibility stamps.
Effective inherited metadata is preserved rather than merged again as fresh local authoring input.
Fresh unsupported dirty output stays owned within its already-authored candidate, without rendering the View twice.

Phase/host/tree consumers pin the description and borrow props while reborrowing app/phase/tree as required.
Existing Window/element/kind checks and runtime handler/head authority remain separate from data lifetime.
The block contains no old tree NodeId, callback, Entity, publication or executable-owner back-reference.
Retaining a data pin after retirement does not authorize a retired handler or candidate presentation.

## Retained data and remaining costs

The whole-block inventory audits every payload in each reachable block, including unindexed retained records.
The directory census separately reports occupied entries, retained payloads, shared payloads and unique blocks.
Blocks are deduplicated within one directory census; independent external pins are explicitly outside that census.
These counts are not heap bytes, Arc strong counts, global publication deduplication or a simultaneous live peak.

New UiTree/topology, node slots, kernels, geometry, child directories and full inventories remain.
Fresh/owned records allocate Boxes; sealing frees those Boxes after moving payloads into block storage.
Source data, candidate Boxes, grouping maps/vectors, blocks and new product structures can overlap during construction.
Each shared slot retains an Arc, with additional capture/parent/phase pins; audits and census use scratch HashSets.
Computed text styles, text-service input, scene and cache outputs retain their independent allocation costs.
Legacy/unsupported owned pinning deep-clones the boxed record; selected consumers may then clone props again.
No claim of zero-cost Arc movement, universal clone elimination or complete live-memory/CPU improvement is made; requested-byte changes are measured separately below.

## Recorded validation and preserved failures

`owner-fixture.json` records exit 0; `owner-fixture.log` reports **6 tests run, 6 passed**.
The run uses pinned Rust, offline/locked dependencies, one Cargo job and the recorded fret-ui test opt-level override.
This is correctness evidence under that configuration, not a production timing baseline.

The failure history remains part of the evidence:

- `owner-initial`: 12 compiler errors, including borrowed move-outs, concrete candidate types and Copy Container handling.
- `owner-corrected`: follow-on test type-import/helper errors; this was not a successful test run.
- `owner-imports`: the first selected test failed before the remaining five ran.
- `owner-characterization`: 4 passed and 2 failed, identifying the partial-shell fixture boundary.
- The fixture's Either branch introduced a logical identity without a corresponding physical shell record.
- The corrected fixture switches physical Text/Spacer kinds through ElementNode; no admission contract was relaxed.
- Accessibility text/Anchored output now borrow; unsupported CommandId setters clone their required owned values.
- Correct detached test types/imports, borrowed matches and Copy Container projection complete the compiler corrections.

The logged panic rejecting mutable shared custody is expected and caught by its passing owner test.
It must not be confused with the earlier uncaught compiler/fixture failures.

The full non-diagnostics UI library passes 1,615 tests, with one existing manual test ignored;
two 20,000-level stack-safety tests are recorded as slow. Probe default and heap-feature suites
each pass 15 tests, with their manual cases ignored. The diagnostics UI library passes 1,624 tests
with the same one manual test ignored. Strict all-target UI Clippy passes without/with diagnostics;
probe all-target/all-feature Clippy, package formatting, layering, ADR, topology, workstream and
whitespace checks pass. The current public `fret --no-default-features` facade suite also passes
90 tests with no skipped tests, including dynamic children, Dialog keys and scoped environment.

## Scope of the six focused tests

| Focus | Executed owner coverage |
| --- | --- |
| Occurrence identity and abort | Real prepare/compose; distinct occurrence blocks; payload/style-buffer identity; parent edges; clone counters; pin reborrow; abort Weak expiration and source-head preservation. |
| Late unsupported output | Text-to-Spacer output remains owned in the prepared candidate; source authors once more and root does not reauthor. |
| Store transitions and inventory | Rebinding/removal/duplicates, raw-node and missing-member exclusions, unindexed block audit/census, shared mutable rejection. |
| Mutable row boundary | Owned synthetic root, shared Stack detachment rejection, actual VirtualList descendants owned and eligible for existing custody preflight. |
| Abort resource custody | Candidate layout/paint prepares independent blobs; explicit candidate cleanup preserves warmed current blobs and delayed input. |
| Stale resource custody | The same custody helper checks StaleEntity and StaleResource rejection while retaining current state and input behavior. |

## Evidence limits and next main-owned steps

The identity test pins the candidate directly, then runs layout/paint on current after abort; it does not present the candidate.
The separate custody tests directly layout/paint detached kernels, without claiming admitted current-head execution.
They manually clean candidate resources before abort/rejection and do not prove automatic backend release on Drop.
Semantics/geometry equivalence is not specifically established by the identity test or aggregate green counts alone.
The unsupported-output test aborts its prepared candidate; successful unsupported commit/presentation is not established there.
The row test covers preflight, not a new replay of the complete detach/reattach transfer.

The old placement/page-COW simulator and its registration were removed after choosing production placement blocks.
Historical experiment archives/results remain unchanged; their numbers are not production performance evidence.
## One same-shape allocation observation

The version 2 injected workload uses 1,000 requested rows and 4,008 actual mounted records.
Both observations start the standard DHAT Profiler before the first local-update enqueue and stop
immediately after successful drive return. Startup, setup, assertions, subsequent actions and
close/exit are outside the profile. The new test invokes the exact prebuilt nextest binary from
locked/offline metadata; its SHA256 is `659ca5dad29b9b609b081b253edc86006de0d3b82d4e205d2b97125c0291542e`.
All 42 selected source/config hashes and that binary are unchanged across execution.

| Observation | Previous isolated window | Shared descriptions |
| --- | ---: | ---: |
| Requested allocation bytes | 86,955,512 | 71,085,504 |
| Allocation/reallocation events | 77,129 | 77,156 |
| Preserved record / probe-kind / lower-kind clones | 4,005 / 4,005 / 4,005 | 0 / 0 / 0 |
| Root / child View authoring | 0 / 1 | 0 / 1 |
| Frame directory writes / child slices | 4,008 / 4,008 | 4,008 / 4,008 |
| Complete phase inventories | 4 | 4 |
| Current directory entries / retained payloads | 4,008 / not separately counted | 4,008 / 4,008 |
| Shared payloads / unique blocks | not separately counted | 4,007 / 2 |

Requested bytes decrease by 15,870,008 (18.250721%); allocation events increase by 27. This is one
same-shape allocator observation per source, not a statistical release campaign or CPU improvement.
Actual layout/measure/prepaint/paint work remains 4,008 / 16,012 / 4,008 / 4,008 calls. The 609 new
program points sum exactly to the new frame byte/event delta. Window close and explicit final exit
succeed after profiling; they do not make it a cleanup/leak measurement.

The new tracked-only peak/end are 27,287,208 / 24,764,072 bytes. The reused root block was allocated
before profiling, so its existing live data is untracked. These lower tracked values must **not** be
presented as full Window/process live-memory savings. Requests include full-size reallocations;
they are not copied bytes, exclusive owner bytes, allocator metadata/RSS or GPU storage. Elapsed
fields include DHAT overhead and are not timing evidence. The older isolated baseline has a
post-run candidate-binary identity only; this run's stronger prebuilt attestation does not upgrade
that earlier tuple retroactively.

The first list/reuse attempts fail at CLI/metadata preflight and execute no test or Profiler;
their original failures remain alongside the single successful measured test. Baseline raw profile,
receipt and fixed-point analysis are retained unchanged for direct comparison. Site attribution
and remaining buffer costs are recorded in the receipt; no old whole-profile percentage is
applied to the new frame.

## Direct allocation-site comparison

The bounded independent intake sums fixed, manually checked, disjoint program points from both
single-action profiles; PP IDs are local to each capture. Its complete arithmetic, top-ten lists,
raw/decoded stacks and unknown remainder are retained unchanged with the receipt.

| Matched direct site | Previous bytes / events | Shared-description bytes / events |
| --- | ---: | ---: |
| Frame by-node mixed/owned slots | 11,336,344 / 13 | 196,536 / 12 |
| Capture-shell children buffers | 5,607,000 / 2,004 | 256,320 / 2,004 |
| Lowering children buffers | 5,671,080 / 2,004 | 5,767,200 / 2,004 |
| New ElementKernelState Boxes | 3,975,936 / 4,008 | 3,975,936 / 4,008 |
| Owned record conversion / clone Boxes | absent at these new sites | 4,128 / 3 and 11,008 / 8 |
| Seal grouping / member scratch | absent at these new sites | 401,416 / 1 and 32 / 1 |
| New local block records / Arc | absent at these new sites | 2,752 / 1 and 64 / 1 |
| Admission set / pending directory | absent at these new sites | 73,736 / 1 and 32,064 / 1 |
| Whole-block audit / census HashSets | absent at these new sites | 308 / 7 and 132 / 3 |

The frame map now stores handles instead of inline records. Capture slots also shrink, but the
lowering tree still allocates `Vec<DetachedMountElement>` buffers. That enum contains inline
`AnyElement` variants, so even its shared variant occupies a large slot: observed child-buffer
requests are consistent with 1,440 bytes per entry, versus 1,416 before. The two lowering-buffer
families do not disappear just because description clone counters reach zero.

The new grouping map reserves against the full 4,008-record count even though this local edit
adds only one two-record block. Admission and identity-validation walks also remain. Selected
fixed groups account for 15,868,696 fewer bytes; unassigned sites account for the remaining
1,312-byte decrease. Unknown totals remain 13,084,680 old / 13,083,368 new bytes; no residual is
assigned to description sharing to force an owner total. The event difference closes exactly as
one fewer frame-slot event plus 28 new conversion/clone/seal/admission/identity/audit/census events.

Taffy/default layout, anonymous flex scratch, both measure-cache site families, Node slots, kernel
Boxes, retained-paint-cache slots and scene buffers have equal requested totals in this matched
site intake. They remain independent targets. Block payload lifetime and all whole-tree visits
are still outside any claim of exclusive-owner bytes or fully local physical reuse.

## Bounded three-scale follow-up

The unchanged full-cycle ignored test also passes on the same prebuilt binary. It executes startup,
panel creation, local edit, two all-dirty updates, unchanged/pointer frames, close and explicit exit
once at each scale. Its combined standard profile is separate from the 609-point local profile.
The historical comparator is the archived frame-heap receipt at `ca8f077e12`, not a new alternating
release pair; lock/source/workload identities and both raw receipts remain explicit.

| Requested rows / local records | Old → new local bytes | Old → new first all-dirty bytes | First all-dirty events increase |
| --- | ---: | ---: | ---: |
| 100 / 408 | 9,360,112 → 7,487,544 | 10,494,340 → 10,278,592 | 441 |
| 1,000 / 4,008 | 86,955,512 → 71,085,504 | 95,990,256 → 96,464,812 | 4,044 |
| 10,000 / 40,008 | 1,029,180,896 → 802,576,040 | 1,178,242,552 → 1,115,269,300 | 40,048 |

Local events increase by 27 at every scale. The 1,000-row first all-dirty requested-byte total
rises by 0.494379%; the extra fresh/owned Box and seal/reference work is real. Unchanged requests
add 88 bytes/two events and pointer requests add 5,636 bytes/seven events at every scale in this
series. All full inventories and all mounted-node layout/paint work remain visible. Initial batch
publication precedes the startup frame's allocation boundary, so that frame does not measure the
new initial-seal cost; the cycle total includes more work but does not isolate it.

The combined 5,878,205,161 requested bytes, 608,230,463-byte profile-wide peak and post-cycle residual
are not local-update values or publication budgets. No percentage of this multi-action profile is
applied to a single frame, no full-live-set conclusion follows, and the three requested-row scales
remain distinct from the plan's exact 100/1,000/10,000 physical-element campaign. The resulting
allocation changes justify keeping new construction and shared-reference costs explicit; they do
not establish release timing, observer overhead or small/all-dirty budget acceptance.

This slice does not establish small/all-dirty budgets, actual-host CPU/GPU timing, owner live-set
budgets, physical kernel reuse, maintained mutation proof or removal of stable-phase inventories.
U26/U27/U28/U18a/U24a and the U29 decision retain their independent open gates.
