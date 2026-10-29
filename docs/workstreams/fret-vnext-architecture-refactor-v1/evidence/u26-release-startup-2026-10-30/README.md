# U26 release startup correction evidence

Baseline: `b8879afb60b70a77993ee89e97af9b8f790cccea`, plus the single saved
`InitialWindowRootLowering::designate` correction. The source diff and owner-file snapshot in
`raw-validation.zip` identify the tested change independently of later worktree edits.

`manifest.json` records the archive SHA-256 and every member's digest and size. The archive retains
the original public release failure, the temporary `InitialWindowRootNotConsumed` diagnostic, the
unchanged public consumer's successful release replay, release/default owner results, final check
commands with timestamps and exit codes, and the focused Codex review receipt. The early profiler
and no-profiler startup failures remain diagnostic experiments, not allocation measurements.

| Validation | Result |
| --- | --- |
| Default root lowering and static initial publication | 12 passed |
| Release root rejection and static publication/custody | 9 passed |
| Release exact preissued root and nested-root success | 2 passed |
| Unchanged public S1 release consumer | 1 passed: 0→1→2, close and exit |
| Strict default-profile UI library Clippy | Passed |
| UI crate formatting, ADR graph, workstream and whitespace checks | Passed |
| Focused correctness and independent Codex adversarial source review | No findings |

The consumer's `Cargo.toml`, `Cargo.lock`, `src/lib.rs` and `tests/starter.rs` match the immutable
[S1 attempt-two archive](../u26-source-author-s1-2026-10-30-attempt2/README.md) byte for byte. The
temporary diagnostic in `ecosystem/fret/src/application.rs` was removed exactly; that file matches
its pre-edit snapshot and the baseline Git blob. No diagnostic print is part of the correction.

Limits: early failure/replay commands did not record per-command UTC and monotonic metadata; their
raw logs are retained without inventing those fields. Final validation has explicit command/result
records. Release compilation reports six existing unused-variable warnings in unrelated widgets;
strict Clippy was run in the default profile only. The independent reviewer inspected source and
did not execute Cargo. No real-GPU run, complete allocation/live-set proof, cold-author retry,
package isolation or release timing campaign is established by this archive.
