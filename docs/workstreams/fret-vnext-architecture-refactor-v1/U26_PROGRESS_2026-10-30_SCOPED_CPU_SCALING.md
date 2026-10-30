# U26 scoped-environment structural follow-up — 2026-10-30

Status: Executed on clean source; selective authoring is proven, physical locality remains open.

Source: `c32c191ab0fabef04e46f5df0bff47ac8cafcba8`, after the
[published environment/input cutover](U26_PROGRESS_2026-10-30_PUBLISHED_ENVIRONMENT.md).
The workload remains version 2. One ignored manual test runs all three row scales once through
`NativeLifecycleFrameDriver` with injected backend and `NullRenderServices`; every Window closes
and every consuming final-exit transaction reaches `Exited` before the after-heap snapshot.
The source was clean before and unchanged after the run. The
[immutable bundle](evidence/u26-scoped-cpu-scaling-2026-10-30/README.md) includes exact commands,
raw output, source/lock/toolchain/test configuration and executable SHA-256 plus the DHAT profile.

## Local update observations

| Requested rows | Mounted records | Root / child authoring | Preserved record clones | Frame records written | Layout / paint calls | Each named inventory scan's visits |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 408 | 0 / 1 | 405 | 408 | 408 / 408 | 1,632 |
| 1,000 | 4,008 | 0 / 1 | 4,005 | 4,008 | 4,008 / 4,008 | 16,032 |
| 10,000 | 40,008 | 0 / 1 | 40,005 | 40,008 | 40,008 / 40,008 | 160,032 |

Each local edit uses zero counted full-root lower/mount, runtime-prepare and retirement operations.
It completes one actual source retirement with zero pending/failed retirements. Shell probing and
lowering each clone the same 405/4,005/40,005 element kinds. Child-slice construction counts are
408/4,008/40,008, containing 407/4,007/40,007 Node IDs; those slice payloads account for
3,256/32,056/320,056 bytes, excluding Arc headers and all nested payloads.

The four inventories are the two pointer dispatches, layout and paint. All are complete. Every
named scan—tree nodes, legacy binding records, static pointer records and code-free frame records—
now reaches all 408/4,008/40,008 records on every call. These four counters still exclude earlier
and nested fields, directories and ancestry work. The preceding
[full-fallback run](U26_PROGRESS_2026-10-30_CPU_SCALING.md) stopped before its named scans; replacing
that early rejection exposes real validation work rather than eliminating it.

The native local-update fixture now requires the exact 0/1 authoring split and zero full-root
counters. It also explicitly requires preserved clones and all frame writes, so authoring locality
cannot be relabeled as physical product reuse. Unchanged/pointer frames author no View and create
no records; they still execute the existing phase work. All-dirty changes continue to replace the
whole scene content. Requested rows are not physical element counts, and fixed bounds do not turn
this mounted workload into a virtualization campaign.

## Rust heap scope and next hypothesis

The three complete cycles allocate 58,505,339 / 534,763,586 / 6,361,220,288 cumulative bytes.
The profile-wide exact byte peak is 843,746,075 bytes. These values include startup, every update,
teardown, instrumentation and result storage; they are not per-edit allocations, independent
per-scale peaks, native/GPU memory or exclusive framework owner costs. After-cycle live bytes are
17,181 / 24,629 / 32,077. The last two increments remain 7,448 bytes / one retained result block;
no harness residue is subtracted to manufacture a zero-live or leak result.

Three large allocation-stack records identify useful owner hypotheses: the frame-record store's
SecondaryMap construction accounts for 970,772,200 cumulative bytes, Taffy engine construction
for 876,149,400, and the record attributed to `NodeKernel::element` for 801,279,072 across 222,084
allocation events, averaging 3,608 bytes per event. These are three stack records in the full
profile, not complete owner aggregates or simultaneously live memory; their maxima must not be
summed into a peak.

Source inspection finds that every `ElementKernelState` currently embeds three optional legacy
model-bound input/area/resizable states and common text/SVG/Canvas phase caches even for a simple
Stack or Spacer. That suggests a bounded data-layout simplification before broad storage work:
measure exact type sizes and evaluate lazy allocation for unused legacy locals, preserving their
real cleanup and conservative code-retention classification. The heap record alone does not prove
which field supplies each byte, justify sharing mutable kernels, or select COW pages versus
placement blocks. Record a fresh source/measurement tuple for any such change.

## Verification and decision boundary

The test executable SHA-256 is
`fc60ebc830df2a969c3c4239bdde1d41f5cdd04b6748982be17fadcbe15d1fd7`.
It was built serially with the pinned Rust 1.92, `--locked --offline`, optional `heap-profile`,
and the recorded test-only UI opt-level override. `nextest` ran only the one explicitly ignored
scaling test with capture disabled. The first `nextest list` invocation rejected unsupported `-j`
before building/running; its raw failure is preserved, and the corrected list uses the existing
Cargo jobs environment setting. There was no failed measurement hidden by retry or subtraction.

This run does not close the fixed-release or actual-GPU protocol. Profile timings are retained in
the existing receipt schema without latency conclusions. Structural counts demonstrate a real
improvement in authoring admission and equally real remaining whole-Window work. U27 still needs
one selected shared-product representation and mutation-boundary proof, with metadata/reference/
retirement budgets; U28/U18a, full U26 scenarios, packaged cold authors and U29 remain open.
