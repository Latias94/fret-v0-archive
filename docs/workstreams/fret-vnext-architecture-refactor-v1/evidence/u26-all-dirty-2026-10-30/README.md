# U26 all-dirty workload validation

The source adds a versioned whole-scene mutation to the internal actual-GPU probe. Its
injected-lifecycle regression passes; the single actual-GPU attempt failed before presentation.
See the [implementation note](../../U26_PROGRESS_2026-10-30_ALL_DIRTY.md) for the outcome and limits.

`raw-validation.zip` retains source relative to `3da7bdf085`, final probe source, the original
compiler/test/lint failures and subsequent green checks, the final format correction and checks,
and the actual-GPU command/log/receipt. `manifest.json` binds the archive and each entry by SHA-256.
The GPU command's exact start time was not recorded; the archive distinguishes the later parent
collection time from a run start.

The final probe nextest run passes 13 tests. Strict all-target Clippy passes. The final focused
format, layering, workstream-state, ADR-graph and diff checks pass. The initially failed workspace
format check reported only an import in the edited workload test, which was then formatted.

The actual-GPU receipt reports Apple M4 / Metal, `success: false`, zero frames, zero admitted
inputs and `SurfaceAcquireFailed { source: Other }`. It supplies failure evidence only. Neither
the injected backend nor this failed run proves actual-GPU version 2 pixels, latency, release
campaign admission, ADR 0345 implementation or U29 passage.
