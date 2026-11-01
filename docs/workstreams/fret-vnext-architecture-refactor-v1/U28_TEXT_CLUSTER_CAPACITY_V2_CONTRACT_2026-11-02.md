# U28 cluster-capacity comparison: same-dependency v2 amendment

Date: 2026-11-02. Source base: `7c9082e1f832e95d17c387d89387f3719612f130`.
Status: prospective bounded diagnostic comparison. U26 through U29 remain open.

This amends only the comparison tuple in the
[original capacity contract](U28_TEXT_CLUSTER_CAPACITY_CONTRACT_2026-11-02.md). Its original
control failures and the six earlier GPU heap profiles remain immutable history. The separate
[Parley repair](U28_PROGRESS_2026-11-02_PARLEY_CLUSTER_COUNT.md) now preserves actual glyphs but
increases its private cluster stride from 24 to 28 bytes on this target. An unpatched-before
versus repair-plus-reserve-after comparison cannot isolate reserve. No old profile is relabeled
as a measurement of this repaired dependency, and no failed corpus is shortened.

## Fixed arms and unchanged behavior

Arm A uses the exact committed production source at this base, with no capacity hint. Before
editing production, capture six new control profiles. Arm B differs in exactly one production
file by the preselected line immediately after `PreparedLine::into_parts`:

```rust
clusters.reserve(layout.clusters().len().min(prepared_glyphs.len()));
```

The two existing slice lengths supply an O(1) additional-capacity hint, not output identity,
an exact count or a universal bound. Keep ordinary Vec growth, range/direction deduplication,
glyph filtering, indices/fingerprints, no-ink/empty/caret handling, final collect/Arc conversion,
shape-cache and atlas/resource ownership intact. A zero hint still processes the line. No
reserve_exact, eager glyph-instance reservation, pool/cache/API, early return or new observer
is allowed. Preserve the exact Inter mark-heavy control and all its assertions; its original
failures belong to the independent correctness record, not an intended capacity RED.

Both arms select the same repaired Parley source/version/features, Cargo.lock, toolchain,
effective feature set, test profile, workload fixture, font supply, Device class and diagnostic
settings. Record the predicted B materializer bytes/hash before A samples, then verify that
exact diff at implementation. Freeze each arm's executable hash before its first profile and
preserve both executable files outside the shared target before a later build can replace them.
Do not toggle a live renderer or use storage diagnostics in either measurement arm.

## Twelve prospective profile invocations

Reuse the unchanged `native_manifest_exact_mounted_full_cycle_heap_evidence` fixture and the
[GPU heap contract](U26_GPU_HEAP_CONTRACT_2026-11-02.md): prepared Device and six literal renders
precede profiling; the measured run retains all nine actions/readbacks, complete pixel/census/
route/resource assertions, close/final exit and after-return owner drop. Include every gross
diagnostic/JSON/readback cost, all-thread Rust allocations and the existing profiler boundaries.
Do not change fonts, warm-up, frame count, profile intervals or reference construction.

Freeze all twelve commands before execution. For each arm run these six isolated processes,
one sample per tuple: 100/current, 100/direct, 1000/direct, 1000/current, 10000/current,
10000/direct. Run all A samples before implementing/building B. The order is not a timing
counterbalance, and these samples do not constitute release timing pairs. Capture the same
original DHAT JSON and all terminal outputs, including failures; stop on the first unsuccessful
process and investigate. No favorable retry, replacement baseline or post-result threshold
change is allowed. Profiles from the other dependency tuple remain context only.

Use pinned Rust 1.92, locked/offline Cargo after any required initial list/build, one build job,
no incremental, the existing shared target and test profile with `fret-ui.debug=0`. Select
`heap-profile,scene-encoding-reference`, with no default features and no storage diagnostics.
Use bundled fonts, font tracing and released-blob cache zero in both arms. Keep the existing
M4/Metal required-adapter behavior and single test thread. Documentation edits do not change
the measured source; every Rust/Cargo/config/font input change must be disclosed.

## Prospective selection and verification

For each matching scale/mode report complete requested bytes/events, profile-window peak and
after-run tracked live values. Cross-check ordinary profile totals against snapshots, keeping
any post-snapshot difference explicit. Freeze the selection statistics as the final standard
DHAT profile's `sum(pps.tb)`, `sum(pps.tbk)` and `sum(pps.gb)`: complete requested bytes/events
and bytes at the one global peak, respectively. `gb` is storage at the common global-peak
instant, not each point's independent maximum; never sum `mb` values as a global peak.
Also report final `sum(pps.eb)`/`sum(pps.ebk)` and all original after-run snapshots. Do not
switch between snapshot and final-profile statistics after observing either arm.
Count new reserve allocations, residual growth and
terminal collect/Arc work; a disappearing old stack is not a cost improvement by itself.
Reuse the old analysis only as an intake, with new program-point indices and actual new stacks.

Require strictly fewer observed gross requested bytes AND events for all six B tuples, and no
observed profile-window peak increase for any tuple, to retain the candidate on this diagnostic
evidence. Endpoint data is reported, not required to be zero or labeled a leak. Failure of any
selection condition requires investigation or rejecting this capacity policy while retaining
the original implementation and all unfavorable records. Only this experiment's own candidate
may be withdrawn; do not restore another user's files.

Arm A's unchanged control behavior is established at the base by the repaired complete suites
and original seven-case/three-wrap hardware preparation control; do not rerun unchanged checks
just to count more tests. After B, rerun that control, complete affected renderer suites,
original required-hardware pixel/resource fixtures for both selections, probe default/combined,
strict affected Clippy and cargo fmt. Independently review the one-line diff and the actual
six-pair diagnostic comparison before integration. Keep the current release/profile controls
separate; no CPU p95/p99, five-pair release, complete owner/copy/live-memory, native surface,
registry-delivery or U29 disposition is established by this selection.

The passive native preflight remains locked. No wake, unlock, caffeinate or session intervention
is authorized. Continue eligible offscreen work; native fixed replay requires a new successful
passive admission before any OS-surface child.
