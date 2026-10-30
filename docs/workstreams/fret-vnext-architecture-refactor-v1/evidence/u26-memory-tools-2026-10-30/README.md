# U26 memory-tool capability follow-up

No Fret allocation baseline is claimed. The external recorder retry failed; a separate standalone
DHAT library capability experiment succeeded.

The second `xctrace Allocations` launch used an existing UI test executable, `caffeinate`, explicit
target stdout and a five-second requested recording. The 45-second supervisor bound expired;
interrupt/termination escalation ended it after 53.02 seconds. No target stdout appeared, so test
execution is unconfirmed. Standard TOC export exited 10 with `Document Missing Template Error`.
The incomplete raw trace is retained and no matching recorder/target process remained afterward.
The console state was not sampled at record start; this does not establish a lock-screen cause.
No further automatic xctrace retry or private trace parser was added.

A separate empty Rust executable pinned `dhat =0.3.3`, used its standard global allocator/profiler,
and built in release mode under Rust 1.92 with one Cargo job and the existing target directory.
It executed a real 4,096-byte allocation: current/total bytes increased by exactly 4,096 and one
block; dropping that allocation restored current bytes/blocks to their initial zero, while total
and peak remained. Standard DHAT v2 `heap.json` was created and parsed. The first experiment has
no Fret dependency and is tool feasibility only, not UI, native/GPU or owner-live-set evidence.

The [upstream documentation](https://docs.rs/dhat/0.3.3/dhat/) describes its required allocator and
profiling overhead; it does not instrument memory accesses or copy functions. Its
[HeapStats](https://docs.rs/dhat/0.3.3/dhat/struct.HeapStats.html) reports Rust heap totals/current
and peaks, while [ProfilerBuilder](https://docs.rs/dhat/0.3.3/dhat/struct.ProfilerBuilder.html)
controls the output and stack bounds. A future probe integration must remain explicit and
separate from diagnostics-off timing, establish Fret execution before admission, and preserve
omissions for native/GPU allocations, pre-profiler work, owner roles and physical copies.

`raw-tools.zip` retains 19 hashed entries: both experiments, original help/provenance, exact
standalone source/lock, raw outputs, standard profile and failed trace. No repository production
source or Cargo graph was changed. U26 complete bytes/live-set and release measurement remain open.

The subsequent [public Fret DHAT feasibility pilot](../../U26_PROGRESS_2026-10-30_DHAT_PILOT.md)
executed after this capability experiment. Its [immutable archive](raw-fret-dhat-pilot.zip) and
[manifest](fret-dhat-pilot-manifest.json) retain a standard Rust-heap profile, public-facade
lifecycle report, exact source/lock/binary identity and the independent review. The pilot passed
64 measured cycles and 128 real UI updates, but remains process-wide feasibility evidence; it does
not establish owner attribution, native/GPU memory, RSS, timing, a leak verdict or U26 admission.
