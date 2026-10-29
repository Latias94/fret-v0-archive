# U26 source-author S1 attempt two

Result: **Pass**, independently replayed on the exact source/path-dependency trial. This is an
automated source-author proxy, not a human onboarding measurement, package-isolation result or
U29 decision.

The task and 60-minute budget were fixed in [protocol v1](../U26_SOURCE_AUTHOR_PROTOCOL_V1.md).
This second attempt used a new empty consumer and committed source baseline `74293a3400`. The
author received only the task, public declarations/documentation and environment paths. No
maintainer API answer, code patch, external model or author subagent was supplied or recorded.
The original failed S1 from [attempt one](../u26-source-author-s1-2026-10-29/README.md) remains
immutable; this result is a new trial, not a retroactive repair.

## Executed behavior

The consumer directly depends on public `fret` with default features disabled and uses only the
standard library otherwise. `ClickCounter` owns its `u32` state. Its `ViewCx::listener` mutates
that View on the real Pressable event. The root publishes a heading, a stable increment button,
and a visible count label whose `test_id` contains the current count.

The independent evaluator rebuilt and ran one locked/offline serial nextest test with Rust 1.92.
It observed the exact public IDs `s1-clicks-0`, `s1-clicks-1`, and `s1-clicks-2`; both pointer
presses returned `Pressed` and each frame returned `Published { windows: 1 }`. The test then
closed the Window with `Closed` and completed final exit with `Exited`. The evaluator found no
preconstructed owner Entity, raw owner-crate import, external signal or direct listener call.

The public test surface reports published identities rather than text pixels or native frames;
heading/button roles and visible text are established from the submitted public source and
primitive lowering, while the count transitions are executed published-ID assertions. This is
the precise S1 source-level evidence boundary.

## Timing and record limits

The author recorded 33 commands and preserved every raw output/hash. One initial test compile
failed with Rust `E0799` (`use<Self>` in a concrete implementation); its failed source snapshot,
output and subsequent one-token correction remain in the archive. The final author endpoint was
501.77 seconds from the conservative trial origin; the evaluator's broad post-completion bound
was 621.03 seconds. No build/cache/download or failed-debug time was subtracted, so both are below
the 3,600-second budget. The finer build-wait split is unavailable.

The author disclosed incidental internal implementation headers and unrelated test lines exposed
by source searches, plus missing Python stdin bodies. The independent evaluator verified 83
consumer-file hashes before and after replay, the framework commit/lock baseline and a clean
framework worktree. These records support the no-maintainer-assistance assessment but cannot audit
all off-channel communication. The evaluator and author were separate Codex contexts; no different
model/provider independence is claimed.

`raw-trial.zip` contains 146 hashed entries: the exact consumer, lockfile, command/timing records,
failed and successful outputs, author report, independent evaluation, evaluator command records,
dispatch receipts and framework provenance. `manifest.json` lists each digest and the limits.

This pass does not establish U24a packaged artifacts, native startup, GPU correctness, S2/S3,
performance, memory gates or U29 Continue. S2's dynamic children/Dialog task still requires a
fresh independent source trial; U24a must repeat applicable tasks against packaged artifacts.
