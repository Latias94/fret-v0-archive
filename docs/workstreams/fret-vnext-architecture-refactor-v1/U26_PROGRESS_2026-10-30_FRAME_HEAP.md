# U26 process allocation deltas per structural frame — 2026-10-30

Status: Executed attribution boundary; complete owner/copy/live-set and actual-GPU gates remain open.

Clean source: `ca8f077e12c8866917401cc8d0a2ed844d85c146`. This adds per-frame allocator observations
to the existing version 2 injected workload; the content and row scales are unchanged. Each
snapshot pair starts before event enqueue and ends immediately after a successful
`NativeLifecycleFrameDriver::drive_window`, before test assertions and evidence-vector storage.
Startup begins after the uninstrumented initial batch publication. The boundary includes input,
runtime polling, publication, layout, paint, injected render/present, completions and safe point.

The frame record retains the existing `HeapSnapshot` and `HeapDelta` values as optional scalar
evidence. Ordinary tests disable observation, even in a heap-feature build, and never query an
inactive Profiler. Within this CPU workload, only the ignored manual test starts its DHAT Profiler. JSON export
occurs after profiling. A delta measures process-wide Rust allocation over this boundary, including
backend/harness work; it is not an exclusive UI owner allocation, copied bytes, per-edit peak or
frame-time measurement. Snapshot max fields remain profile-wide.

## Observations

| Requested rows | Mounted records after setup | Local update bytes / events | Unchanged present bytes / events | Pointer-only bytes / events |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 408 | 9,360,112 / 8,568 | 677,604 / 41 | 746,176 / 198 |
| 1,000 | 4,008 | 86,955,512 / 77,129 | 5,437,188 / 50 | 6,016,768 / 235 |
| 10,000 | 40,008 | 1,029,180,896 / 761,300 | 46,870,596 / 61 | 54,085,720 / 280 |

Local edits continue to author root/child 0/1, with zero counted full-root fallback. They still
write all 408/4,008/40,008 records and clone 405/4,005/40,005 preserved records. Unchanged and
pointer-only frames write no records and author no View, but their allocation bytes still grow
with mounted content. Two phase inventories run on unchanged frames, three on pointer frames
and four on local-edit frames. All are complete; every named scan reaches the full product.

The two all-dirty frames respectively allocate approximately 10.49/10.48, 95.99/95.98 and
1,178.24/1,178.23 MB at the three row scales. Raw receipts retain exact values and all other
frame/cycle observations. These are
cumulative requested allocation bytes within each boundary, not maximum simultaneously live
memory. A negative net-live delta on a frame is release of previously observed storage, not a
negative allocation count.

All three cycles close and reach explicit final exit. After-cycle live bytes are now
18,133 / 26,533 / 34,933; adding frame heap scalars increases the retained result-vector payload.
That residue remains included. This observation format is a new source/measurement tuple and is
not used to rewrite the preceding cold-kernel comparison or claim an additional memory saving.

## Execution and next decision

```text
CARGO_BUILD_JOBS=1 cargo nextest list -p fret-vnext-render-probe --features heap-profile \
  --config profile.test.package.fret-ui.opt-level=0 --locked --offline --message-format json

CARGO_BUILD_JOBS=1 cargo nextest run -p fret-vnext-render-probe --features heap-profile \
  --config profile.test.package.fret-ui.opt-level=0 --locked --offline -j 1 \
  --run-ignored only -E 'test(u26_injected_backend_structural_scaling_evidence)' --no-capture
One test passed; 15 ordinary tests skipped. All seven frame snapshots at every scale are present.
```

The [immutable bundle](evidence/u26-frame-heap-2026-10-30/README.md) contains complete command
and raw output, selected source, source/lock/toolchain/test tuple, test-executable SHA-256, standard
DHAT profile and a checked scalar summary. The source is recorded clean before and unchanged
after execution. No concurrent task Cargo ran during this profile. Console lock was observed
at `2026-10-30T06:36:20Z`; no new actual-GPU result is claimed.

This evidence narrows the optimization target: View authoring admission alone leaves substantial
publication, validation and ordinary frame allocation. It supports measuring immutable shared
description products, mutable-kernel custody and compact scene execution as separate U27/U28
changes. It does not select their representation, waive exact mounted-element scales, establish
GPU/display latency, or admit U26/U29. Full release sampling and remaining workload scenarios,
complete allocation/copy/live-set owners and package-isolated authors remain required.
