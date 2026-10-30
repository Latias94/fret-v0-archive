# U26 scoped-environment CPU scaling evidence

Clean source: `c32c191ab0fabef04e46f5df0bff47ac8cafcba8`.

`raw-validation.zip` contains the exact commands, raw output, clean before/after source state,
toolchain/lock/build configuration, test executable hash, structured receipt, standard DHAT
profile and selected source files. `manifest.json` hashes the ZIP and every archived entry.
The initial `nextest list -j 1` CLI rejection is preserved separately; it ran no test. The corrected
list uses `CARGO_BUILD_JOBS=1`, while the subsequent measured run also specifies `-j 1`.

One ignored test executes the existing workload version 2 at 100/1,000/10,000 requested rows, using
the native lifecycle's real publication/layout/paint path and injected `NullRenderServices` backend.
All three close and explicit final-exit assertions pass. The local child update authors root/child
0/1 and uses no full-root fallback, but still clones 405/4,005/40,005 preserved records and mounts
408/4,008/40,008 records. Four phase inventories are complete and each named scan visits
1,632/16,032/160,032 records/nodes per local frame.

This is structural and process-wide Rust heap evidence. It is not actual-GPU, release timing,
exact 100/1,000/10,000 mounted-element scaling, a virtualized workload, exclusive owner allocation,
complete live-set accounting or U26/U27 admission. The
[progress note](../../U26_PROGRESS_2026-10-30_SCOPED_CPU_SCALING.md) states the observations and
decision boundary. Earlier full-fallback evidence remains unchanged in its separate bundle.
