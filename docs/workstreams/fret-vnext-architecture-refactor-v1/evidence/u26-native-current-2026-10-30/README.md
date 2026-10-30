# U26 current-source native release attempt

Result: **Failed before presentation; no rendered-frame measurement.**

The default-feature release probe was built from clean source `acaf6b25a4` with pinned Rust 1.92,
the workspace lock, `--locked --offline`, one Cargo job and the shared target. The standard heap
feature was absent. The build succeeded; its executable SHA-256 and complete command/results are
retained in `raw-attempt.zip` and indexed by `manifest.json`.

At preparation, the system reported `IOConsoleLocked = false`. By the actual native invocation,
after the release build, it reported `true`. The visible-window local-edit diagnostic run created
the Apple M4 / Metal backend and one surface, then failed with
`Render(SurfaceAcquireFailed { source: Other })`. It returned failure after approximately one
second, with zero presented frames, zero admitted inputs, zero completion observations, no resize
and no release acknowledgement. The lock observation and acquisition failure are recorded together;
this does not isolate screen lock as the only possible cause.

No repeated native attempt or heap-profile run was made while that locked state remained the latest
observation. The earlier unlocked observation is not used to relabel the failed run. System fonts
were not frozen, the remaining workload/counter gates were not admitted, and no GPU timing,
display latency, memory saving, U26 completion or U29 verdict follows from this attempt.
