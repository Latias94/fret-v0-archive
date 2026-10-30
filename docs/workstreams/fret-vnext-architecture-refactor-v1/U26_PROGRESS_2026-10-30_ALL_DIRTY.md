# U26 all-dirty workload — 2026-10-30

Status: Internal workload and injected-lifecycle proof implemented; actual-GPU execution failed before presentation.

Authority: [U26](../../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md#u26-establish-the-actual-gpu-workbench-and-cost-baseline)
and the [draft measurement protocol](evidence/U26_MEASUREMENT_PROTOCOL_V1.md).

## Outcomes and ownership

The internal probe adds `--scenario all-dirty`. Its first top-control click still creates the
independent child Entity. Subsequent clicks update both the root scene revision and the child
scene revision through real `UpdateCx` operations. Every authored row's text and paint, the root
and child labels, and the root background change while keyed topology and row count stay fixed.
The child's independent local-edit count remains unchanged.

`LocalPanel::render` publishes the observed scene revision to the probe; the input handler does
not manufacture a rendered observation. Each request names its expected revision, each frame
exports `scene_revision`, and the final receipt reports `scene_updates`. Existing local-edit,
unchanged-present and pointer-only journeys retain their separate revision checks and request
accounting.

This changes shared content, so receipts now carry `workload_version: 2` independently of the
schema version, which remains 3. Earlier receipts without a workload version remain integration
history and cannot be used as a same-content baseline for version 2. The workload mutates all
source content; it does not claim that clipped rows are drawn or every layout node is visited.

## Verification

The existing native-lifecycle proof uses the actual UI/layout/paint path with an injected backend
and three visible rows. It creates the child, performs a local edit, and drives two consecutive
all-dirty updates. Each update must produce the Window background plus three row quads, preserve
their count, and change every captured background paint. The local revision remains 1 while the
scene revision advances 0 → 1 → 2. Subsequent unchanged and pointer-only frames preserve authoring
counts and both revisions.

The first implementation exposed an import error and an incorrect test assumption about the
`full_rebuild_*` counters. Those counters cover the named full-root fallback route; whole-root
placement publication can take another route. The corrected all-dirty assertions observe actual
frame construction and painted quads instead. The local-edit fallback assertions remain.
Strict Clippy then identified three parity expressions, corrected with `is_multiple_of`.
A final workspace format check found only the edited test import's formatting; that import was
formatted and the focused format check passed. Failures remain in the raw evidence.

The final focused nextest run passes 13 tests. Strict all-target probe Clippy, layering,
workstream state, ADR graph and diff-whitespace checks pass. These are behavior and source checks,
not GPU pixel or performance evidence.

## Actual-GPU attempt and remaining work

One visible, diagnostics-on development-profile attempt used 100 rows, two warmup requests and
eight measured requests. It created an Apple M4 Metal surface but failed with
`SurfaceAcquireFailed { source: Other }` before the first presentation. The receipt contains
zero frames and zero admitted inputs. A nearby console observation reported a locked session;
that observation does not prove the exact backend cause. No unchanged-environment retry was made.

The [immutable validation bundle](evidence/u26-all-dirty-2026-10-30/README.md) retains the original
compiler/test/lint/format failures, green checks, source diff and failed GPU receipt. Actual-GPU
version 2 execution, pixel comparisons, mounted-element scales and the diagnostics-off frozen
release campaign remain open. The other workload rows, complete byte/live-set attribution,
source-author S2/S3 and U24a also remain open. ADR 0345 stays **Not implemented** and U26 is not
complete.
