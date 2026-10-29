# U26 source-author S2 attempt one

Result: **Fail — protocol delivery incomplete**, independently evaluated. The final consumer's
behavior test passes on replay, but the required `AUTHOR_REPORT.json` was never delivered. A
successful Cargo run does not override that missing protocol deliverable.

The [frozen task and 90-minute budget](../U26_SOURCE_AUTHOR_PROTOCOL_V1.md) were unchanged. A new
automated author context began with an empty consumer at source baseline `7ea2cf5918`, public
documentation/declarations and a permitted path dependency on public `fret`. No maintainer API
answer, patch, external model or author subagent was supplied. The author terminated with an empty
result after its final successful test and partial record assembly. Neither maintainer nor
evaluator fabricated the absent report or repaired the consumer afterward.

## Independently executed behavior

The evaluator replayed the exact final consumer with pinned Rust 1.92, one serial locked/offline
nextest command: **1 test passed, 0 skipped**, exit 0. The source and lock digests stayed unchanged,
the framework stayed at the baseline with a clean worktree, and direct dependencies/imports used
only public `fret` and the standard library.

The delivered sequence begins with no panels, creates two child Entities from an admitted Add
event, independently increments their state, reverses keyed panels and exercises the new first
row, closes one and adds a new zero-state panel while retaining its survivor's count. A child
opens a modal Dialog; a nested Dialog receives the topmost click, Escape dismisses only that
layer, the outer ordinary close action restores its child trigger, and reopening/outer Escape
also restores it. The replay records 15 pointer events, two Escape presses, eight focus assertions,
16 published frames, one Idle frame, and successful Window close/final exit.

These are evidence for the final authored sequences. Both Dialog contents fill the viewport;
the background click therefore does not isolate a backdrop-only modal barrier. Outside dismissal
is explicitly disabled. Earlier Tab traversal and focus-wrap assertions were removed after an
executed 32-Tab attempt left focus `None`; those outcomes remain unverified. That original failure
is retained and was not diagnosed or fixed by this evaluation.

## Why the S2 gate remains failed

The required final report must state behavior claims, executed evidence, wrappers/dependencies,
complete available time accounting, assistance and limitations. Partial notes and raw outputs
cannot stand in for the absent author-owned report after terminal completion. Ten early Python
stdin programs were also not archived; later commands preserve their stdin. Raw compiler/API
failures, the failed Tab test and the successful final consumer remain intact.

The evaluator's conservative terminal UTC bound is about 18 minutes 50 seconds, within 90 minutes;
this is not a measured budget overrun. No search/debug/build waiting was excluded. Exact final
author accounting is missing, and incidental implementation/private helper exposure is disclosed.
Available records show no maintainer assistance, without claiming a full off-channel audit or
different-model/provider independence.

`raw-trial.zip` preserves 121 hashed entries with original input, exact consumer, command records,
source revisions, failed/successful outputs and independent `EVALUATION.json`. The manifest lists
the absent report as absent. This archive is immutable; a fresh author requires a new trial ID.

This is not an S2 pass, package-isolation evidence, native/GPU result, S3 outcome, performance
campaign or U29 decision. The [S1 second attempt](../u26-source-author-s1-2026-10-30-attempt2/README.md)
remains a separate source-level pass.
