# U26 S2 source-author attempt four

Result: **independent behavior replay passed; strict frozen-trial protocol did not pass**.

The standalone consumer uses one public `fret` path dependency with default features disabled and
the standard library. It contains no runtime/UI/host/renderer dependency or import. The executed
TestApp regression starts with no child panels, creates two stateful children from an admitted Add
action, increments each independently, reorders keyed panels, closes one, adds a replacement,
opens nested Dialogs, checks modal pointer and keyboard barriers, dismisses the topmost Dialog with
Escape, closes the outer Dialog through its control, restores focus and reaches explicit final
exit, which closes the Window. All 15 reported outcome records are supported by the executed test;
there is no separate Window-close regression or nested ordinary-close execution claim.

The authoring clock recorded 1,737 seconds (28 minutes 57 seconds), below the 90-minute budget, and
the author delivered `AUTHOR_REPORT.json` and `finish.json`. The report correctly declines a clean
trial pass because two protocol deviations occurred:

1. An early public-declaration filter exposed some private declaration signatures while discovering
   APIs. It did not expose framework test bodies, probes, fixtures or prior consumer solutions, and
   the filter was narrowed afterward.
2. An interrupted recorded formatting invocation raised before the recorder could write its canonical
   command entry. Its missing raw record is disclosed; later final commands and the finalization
   record are complete.

An independent evaluator replayed the final unmodified consumer once with locked/offline Rust 1.92
nextest: one test passed. Eight consumer-file hashes, frozen source/lock and author evidence were
unchanged. Positive pointer controls prove that the same coordinate activates Add before a modal,
is blocked under either modal, and targets only the topmost increment while stacked. Panel 2 keeps
its non-zero count while the removed sibling is replaced by a zero-count panel. The replay cannot
repair either protocol failure. A literal parent continuation after a `completed:null` tool outcome
is recorded separately; it supplied no API guidance and did not reset the original author clock.

The 175-entry `raw-trial.zip` preserves the prompt, consumer, lock/toolchain, all completed command
logs and raw outputs, recorder and snapshots, reports, finalization, evaluator replay and the two
deviation records. `manifest.json` hashes every entry and the archive. The behavior result is useful
public API feedback; S2 remains
open for a clean protocol-valid trial, and this is not U24a packaged, native, GPU or human-onboarding
evidence.
