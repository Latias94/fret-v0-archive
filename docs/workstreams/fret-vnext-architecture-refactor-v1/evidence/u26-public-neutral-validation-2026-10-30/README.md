# U26 public neutral composition validation

Implementation source: `3a9948f72e`.

Result: **Two public-only facade behavior tests passed**, including both stable-ID/no-ID Dialog
trigger cases; **73 no-default-features fret library tests passed**; strict all-target Clippy and
format checks passed. The complete facade compiler/runtime gate also passed under a controlled
local PATH with no `cargo-nextest`. The helper uses Cargo's built-in serial library tests while
authoritative local fixture/owner checks use nextest.

The six-lens Codex review and independent validator confirmed a P1 prerequisite regression in
the initially proposed nextest helper step and a P2 missing focus-None regression guard. The
final source resolves both without new CI installs, fallback orchestration, public wrappers or
focus policy. Original findings/validator outcomes and successful follow-ups remain separate.
The first merge leaf returned no artifact and was retried once; complete report/cost artifacts
were captured before the final report handle was closed. No external provider was used.

`raw-validation.zip` contains 56 hashed entries: unresolved-builder compiler failure, stale-focus
runtime failure, successful owner/downstream checks, no-nextest gate evidence, review/resolution,
committed sources/locks and the next slice's initial-zero characterization. That scratch counter
fails after an Idle initial frame because the initial `test_id` cache is still empty. It is a
maintainer proof of remaining work, not a cold-author trial and not fixed by this source.

The public facade directly supplies the existing target neutral components and observes focus
from the current post-rebuild snapshot. This does not migrate the old recipe catalog, complete
initial-state observation, freeze U15a, pass fresh S1/S2 or package-isolation, or decide U29.
Actual schema 3 GPU observations are in a separate
[integration bundle](../u26-schema3-gpu-2026-10-30/README.md).
