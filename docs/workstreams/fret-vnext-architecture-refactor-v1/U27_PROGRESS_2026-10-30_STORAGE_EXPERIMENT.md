# U27 candidate custody and description-storage experiment — 2026-10-30

Status: Test-only characterization; production storage and mutation-proof replacement remain open.

The [U26 frame allocation evidence](U26_PROGRESS_2026-10-30_FRAME_HEAP.md) establishes that selective
View authoring still leaves whole-Window reconstruction and substantial process allocation. This
slice characterizes the existing candidate-failure boundary and compares two private description
layouts before any production product is shared. Neither layout is installed in publication,
layout, input or rendering, and no existing retained audit is removed.

## Current-product failure custody

`publication/storage_safety_tests.rs` uses a real authored child placement and a warmed current
product. It holds a real pointer-down across detached candidate preparation, changes only the
candidate's cache/focus state, and runs its resource cleanup. Candidate abort, a later Entity
revision and a later Resource revision must all preserve the original head, pointer capture,
focus, geometry, text cache and prepared text blobs. Resource values reflect only their explicit
updates, while carrier counts return to the previous boundary and no recovery reporter remains.

The delayed pointer-up then activates the original current control exactly once. A later complete
replacement retires the old publication; invoking its saved binding must fail with that exact
`StalePublication`, before handler lookup or author code. Text resources are released by their
current owner once, and explicit Resource removal runs its destructor once. The caller keeps its
strong root Entity alive through prepare/commit; publication routes do not become Entity owners.

These tests cover current warmed-resource custody, not cleanup of resources prepared by the
candidate itself. The delayed event is held by the test, not a real host queue. Rejection after a
competing successful head swap, destructor failure, in-flight resource retirement, nested overlay
state and shared physical kernels still require their existing or future owner proofs.

## Bounded description experiment

`publication/storage_experiment_tests.rs` captures the same actual authored frame records and
child edges from an unchanged shape before and after one nested panel edit. Only that child View
rerenders. It checks the dirty placement text changes from `panel 0` to `panel 1`, while the real
current path still clones preserved records and writes every mounted record.

One candidate groups immutable descriptions by placement owner. The other groups descriptions
sorted by element ID into fixed pages of 64 records. Both consume the same replacement members,
including unchanged descriptions inside the dirty placement. Touched pages copy their clean
neighbors and directly clone fresh dirty payloads. A fully dirty replacement compares both layouts
without first copying obsolete data. Candidate drops release extra Arc references and leave old
descriptions unchanged; the actual detached publication draft is aborted without changing its head.

The fixture admits only Stack, Text and Pressable records and checks Pressable's optional
`active_descendant` is absent. Child topology is converted from tree-local NodeIds to element IDs;
`FrameElementRecord` is not generally free of NodeIds. This is not a sanitizer or a production
cross-tree reuse proof.

Counts are explicit description clone operations, child-edge entries, directory writes, shared Arc
clones and the page-probe pass. Reported shallow payload bytes use inline record size plus child
edges; they exclude nested payloads, allocator costs, headers and actual memory traffic. Input
capture, initial layout construction, owner grouping, replacement-map construction, reconstruction
lookups, reference release and all mutable kernel/tree/resource work are outside patch counters.
Those exclusions prevent using this experiment as a complete allocation or total-work comparison.

The fixed-shape experiment does not handle insertion, removal, reorder or changed ownership.
Element-ID page order is not the current tree's slot order, and a page index or another ordering
could change its costs. Results can compare these concrete layouts; they do not select a final
production representation or satisfy U27's physical-node, time/byte and mutation-proof gates.

## Observed description operations

| Requested rows | Actual records | Current preserved clones / record writes | Block patch payload / clean clones | Page patch payload / clean clones | Block / page directory entries |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 405 | 402 / 405 | 2 / 0 | 128 / 126 | 4 / 7 |
| 1,000 | 4,005 | 4,002 / 4,005 | 2 / 0 | 128 / 126 | 4 / 63 |
| 10,000 | 40,005 | 40,002 / 40,005 | 2 / 0 | 128 / 126 | 4 / 626 |

All scales have two replacement members, four owner groups and three shared clean block handles.
The block patch's shallow payload metric is 2,760 bytes at every scale. The page metric is
176,872 / 176,832 / 176,824 bytes, and its full probe pass visits all 405 / 4,005 / 40,005 records.
Candidate directory capacities are 160 bytes for blocks and 112 / 1,008 / 10,016 bytes for pages;
these metrics exclude their payloads and all other directories.

Fully dirty replacement copies every description exactly once in both layouts, with equal shallow
payload metrics of 560,512 / 5,542,912 / 55,366,912 bytes. This checks replacement construction,
not global authoring, resource preparation, layout or whole-frame cost. The differing page-directory
work and uncounted grouping/index preparation remain explicit.

This experiment's Fragment/Stack fixture has fewer records than the U26 native workbench. Its
405 / 4,005 / 40,005 record counts must not be substituted for that workload's 408 / 4,008 / 40,008,
and neither requested-row series is the plan's exact physical-element scale.

## Validation and evidence

The [immutable validation bundle](evidence/u27-storage-experiment-2026-10-30/README.md) retains
received source, final source, original compile/runtime failures, corrected execution, exact
commands and the independent source review. Without diagnostics, 1,612 ordinary library tests
pass; with diagnostics, 1,621 pass. Both retain two explicitly ignored manual tests. The separate
manual three-scale experiment passes one test. Builds use pinned Rust 1.92, one Cargo job, the
shared target, `--locked --offline` and a test-only `fret-ui` optimization-level override of zero;
these are correctness/operation observations, not release timings.
Strict all-target UI Clippy passes both without and with diagnostics; crate formatting, layering,
ADR graph, workstream-state and whitespace checks also pass.

The final independent source review confirms the three representation-report corrections and
the dirty-text oracle, with no remaining must-fix finding. It ran no Cargo. U26 release/native
workloads, U28/U18a, packaged authors and U29 remain open.
