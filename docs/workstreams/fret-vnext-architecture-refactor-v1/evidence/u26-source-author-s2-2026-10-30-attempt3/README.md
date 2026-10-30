# U26 S2 source-author attempt three

Result: **Failed protocol; independently replayed behavior passed.** This is a new source-level
automated-author trial at `ce0797e247810ab4bb1f1569a6e5b278f2e7d4fe`. Earlier attempts stay unchanged.

The author used an immutable detached framework worktree and a fresh standalone consumer. Its
direct dependency is public `fret` with default features disabled, plus the Rust standard library.
An independent evaluator executed one locked/offline Rust 1.92 nextest regression with one build
job. All six consumer files retained the same hashes before and after replay.

The executed regression distinguishes surviving state from default reconstruction: the surviving
panel keeps the non-zero count `2` across reorder, removal of the other panel, and a later add;
the new panel starts at zero. The evaluator also accepted the exercised modal barrier, focus entry,
ordinary dismissal, Escape, focus restoration, Window close and final exit assertions. This is
public TestApp behavior, not native/GPU or package-isolation evidence.

The whole trial fails its original rules. `AUTHOR_REPORT.json` and `finish.json` were not delivered
before the author terminated with `completed: null`. Its tenth command also printed an internal
framework test module, exceeding the permitted public documentation/declaration reading boundary.
Whether that test was used as a starting solution cannot be established. No maintainer API answer
was observed, but the missing assistance report prevents accepting the full no-assistance gate.

The trusted parent UTC/monotonic origin and terminal observation bound this attempt to about
1,200 seconds, below the original 90-minute budget, with no build/cache wait subtracted. They do
not substitute for an exact author finish record. The recorder preserved 35 command entries,
35 raw outputs and 35 consumer snapshots; these records were not repaired after evaluation.

`raw-trial.zip` retains 142 hashed entries: original prompt and recorder, source/lock provenance,
consumer, all command records and snapshots, terminal observation and independent evaluation/replay.
`manifest.json` binds every entry and the archive checksum. The immutable framework source remains
available at its named Git commit; the archive does not duplicate the complete framework tree.

S2 remains open for a fresh valid trial. This result neither demonstrates a 90-minute framework
overrun nor permits a U29 Continue decision. S3, U24a packaging and runtime cost admission remain open.
