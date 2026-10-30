# U26 optional probe Rust heap observations — 2026-10-30

Status: Opt-in instrumentation implemented; native frame heap observations await an executable display session.

## Outcomes and ownership

The internal probe now has a native-only optional `heap-profile` feature with pinned `dhat 0.3.3`.
The feature installs the standard DHAT allocator; `--heap-profile PATH` additionally starts its
standard Profiler. The normal dependency tree does not contain DHAT. The unprofiled timing
campaign requires the feature to be absent, including when a feature-enabled binary has no active
Profiler.

The probe opens its receipt and reserves a new heap path before profiling, rejects existing paths
and ordinary receipt/profile aliases, and starts profiling before constructing the runtime.
Profiler drop precedes receipt construction and serialization. Empty, truncated or non-DHAT-marked
JSON fails the run while retaining its failure receipt. An early runtime/event-loop error also
passes through receipt finalization rather than bypassing it. Startup preflight rejection can
leave the newly created empty receipt; it never rewrites an existing profile.

Standard `HeapStats` snapshots surround each real redraw callback. Presented frames carry those
snapshots and cumulative-allocation/signed-live deltas. A separate redraw list also preserves
callbacks with no presented frame. Its frame-index interval binds the observation to any appended
frames without inventing a frame for failed acquisition. The list's own growth happens after the
sampled callback boundary and remains in the full profile.

The before-runtime and event-loop-returned snapshots have explicit boundaries. The latter follows
Probe destruction but still includes shared probe state, its Device clone and receipt inputs.
It is not process exit or a complete owner live set. Allocation totals include standard DHAT
reallocation semantics and instrumentation storage; background-thread changes are process-wide,
not exclusive callback attribution. Copies, RSS, native/GPU memory and exact owner costs remain
outside these counters.

## Verification

Focused default and feature nextest runs each pass 15 tests. The feature test starts/stops an actual
standard Profiler around a Rust allocation, reads its resulting JSON, and proves an existing
sentinel path is preserved. The default test rejects profiling before file creation. The existing
actual UI/layout/paint lifecycle proof continues to pass in both configurations. Strict all-target
Clippy passes for both; format, layering, workstream and ADR checks pass.

CLI preflight confirms the default executable rejects `--heap-profile` without creating either
requested file, the default direct dependency tree excludes DHAT, and the feature executable
rejects an existing heap path without changing it. These preflight operations do not start a
native event loop or render. The independent source review found no required correction. Its
format-check qualification is retained: parsing and DHAT v2 Rust-heap markers are checked, not a
second implementation of the complete DHAT schema.

The [immutable validation bundle](evidence/u26-heap-profile-2026-10-30/README.md) retains the final
commands, raw outputs, source/lock identity, CLI assertions and source review. The display remained
locked; no repeated drawable attempt or successful native frame heap measurement is inferred.
This instrumentation does not close the remaining U26 counters, workloads, memory budgets,
diagnostics-off release campaign, author trials or ADR 0345 implementation.
