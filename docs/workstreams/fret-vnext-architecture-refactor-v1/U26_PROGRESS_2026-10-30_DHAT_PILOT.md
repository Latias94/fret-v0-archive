# U26 public Fret DHAT feasibility pilot — 2026-10-30

Status: Maintainer-assisted feasibility evidence; not a complete U26 memory campaign.

Authority: [U26](../../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md#u26-establish-the-actual-gpu-workbench-and-cost-baseline),
the [draft measurement protocol](evidence/U26_MEASUREMENT_PROTOCOL_V1.md), and the
[memory-tool follow-up](evidence/u26-memory-tools-2026-10-30/README.md).

## Run

The scratch package used only the public `fret` facade with default features disabled and pinned
`dhat = 0.3.3`. It ran with Rust 1.92, one Cargo job, offline resolution, the release profile with
one line of debug information, and the shared repository target directory. The run source was
commit `3da7bdf085` plus the exact dirty source patch recorded in the archive; the all-dirty probe
implementation was subsequently committed as `ca0efbd367`. The measured release executable is
retained in `raw-fret-dhat-pilot.zip` before later shared-target builds can replace it.

The standard `dhat::Alloc`, `dhat::Profiler`, and `dhat::HeapStats` were used. Four warmup cycles
and 64 measured cycles completed. Each measured cycle created a public `TestApp`, performed two
real pointer presses through the current publication, checked public IDs for revisions 0 → 1 → 2,
closed the Window, observed `TestExit::Exited`, and dropped the exit handle. This produced 128
measured UI updates/publications and 64 completed close/final-exit journeys.

## Observed result

The run exited successfully. The measurement phase allocated 69,631,232 bytes in 105,856 blocks
under DHAT's allocated mode, with net live change 0 bytes / 0 blocks between phase endpoints.
Every completed cycle's `finalexit` sample retained 9,789 bytes / 122 blocks. The exact profile-wide
peak was 604,741 bytes / 487 blocks and includes warmup; the 509,361-byte measurement boundary
maximum is only a sampled maximum. Public-ID assertions contribute to the totals: the independent
review measured 27,520 bytes / 960 blocks across those assertion boundaries.

These numbers describe process-wide Rust global-allocator activity during the Profiler lifetime.
DHAT totals include its reallocation accounting and do not measure bytes copied, RSS, native/GPU
memory, timings, or owner attribution. The run retains residuals and does not make a leak claim.
Release assertions remained active because the pilot uses ordinary `assert!`/`assert_eq!`, and all
64 successful journeys completed Window close and final exit.

## Evidence and limits

The [immutable archive manifest](evidence/u26-memory-tools-2026-10-30/fret-dhat-pilot-manifest.json)
binds the standard heap profile, structured report, exact source/lock/binary provenance, command
logs, source patch and independent review. The ZIP passes `testzip` and every entry hash check.
Effective RUSTFLAGS, Cargo configuration provenance and profile override environment were not
recorded by the run and remain explicitly unknown.

This is evidence that a bounded standard heap probe can execute through the public Fret lifecycle.
It does not establish per-owner live sets, native or GPU allocation cost, full mounted-element
scaling, memory budgets, frame timing, actual rendered pixels, cold-author behavior, or U26/U29
acceptance. The next internal probe integration may use the same facility only behind an explicit
feature and must keep heap observations separate from diagnostics-off timing baselines.
