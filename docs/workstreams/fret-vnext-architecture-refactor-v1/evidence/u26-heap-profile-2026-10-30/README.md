# U26 optional heap-profile validation

`raw-validation.zip` retains the probe feature source diff, final files, Cargo.lock identity,
12 serial validation/preflight commands and raw outputs, CLI assertions, sentinel contents and
independent source review. `manifest.json` binds each member and the archive checksum. The
[implementation note](../../U26_PROGRESS_2026-10-30_HEAP_PROFILE.md) defines the measurement scope.

Default and feature nextest each pass 15 tests. Both strict all-target Clippy runs pass, as do
format, layering, workstream and ADR checks. Preflight rejects feature-unavailable requests and
existing profile paths before starting a display loop; default direct dependencies exclude DHAT.
The feature's unit test actually produces standard DHAT output; no real native/GPU frame profile
has yet executed successfully for this source. The locked-display failure from the preceding
all-dirty slice remains separate.

The raw bundle is source/tool feasibility evidence, not U26 campaign admission, owner attribution,
native/GPU memory, copy bytes, RSS, frame timing or a U29 decision. A feature-enabled executable,
even with Profiler inactive, is excluded from the unprofiled timing campaign.
