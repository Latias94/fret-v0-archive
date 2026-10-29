# U26 source-author S1 attempt: failed public composition

Result: **Fail**, independently replayed. This is an automated source-level authoring proxy, not a
human onboarding-time result, package-isolation proof, or U29 decision.

The task and 60-minute budget were fixed in [protocol v1](../U26_SOURCE_AUTHOR_PROTOCOL_V1.md) before
the fresh author began. The author could use the public `fret` package, documentation, and TestApp
surface, with a source-level path dependency. No maintainer API answer or patch was supplied.

The required sequence was published count zero, a real increment-button activation, count one,
a second activation, count two, acknowledged Window close, and final exit. The delivered counter
does not compile: public shadcn heading/Button/Label use the old element/callback contract while
the public View path requires vNext `IntoElement` and typed listeners. Independent replay returns
101. The counter test never executes, so none of its count or pointer-coordinate assertions pass.

A separate text-only lifecycle test executes and passes, returning `Closed` and `Exited`. It does
not implement the counter and cannot satisfy S1. An earlier author assumption that the first
`frame()` must return `Published` failed; that failure and its source snapshot are retained before
the text-only correction. Initial count observation and pointer-coordinate convenience questions
remain unverified; they are not asserted as independently reproduced runtime defects.

Authoring wall time is 964.96 seconds (16.08 minutes), with zero build/download wait excluded.
This is within 60 minutes and is not a time overrun or a time-to-success measurement. The evaluator
recomputed the clock interval and replayed both targets. Source/manifest digests match, including
all 89 entries in the author's checksum index. API source `1f9b4f1e05` and actual checkout
`438bf870fa` differ only in 15 `docs/` paths; implementation sources are identical.

## Raw evidence

- `original-prompt.txt` and `start.json`: original task and start metadata.
- `AUTHOR_REPORT.json`: unchanged author's claims, attempts, timing, assistance and limitations.
- `EVALUATION.json`: independent terminal verdict, source comparison, digests and executed behavior.
- `evaluator-command-001.*`: counter replay, exit 101.
- `evaluator-command-002.*`: lifecycle-only replay, exit 0 and one executed test.
- `evaluator-command-003.json` and `evaluator-command-004.*`: provenance and targeted API inspection.
- `raw-trial.zip`: all original consumer files, Cargo manifest/lock, sources, failed source snapshots,
  command records/raw outputs, recorder, task copies and checksum index, under `consumer/`.
- `manifest.json`: digests, parent-recorded author/evaluator handles, exact baselines and limits.

The raw consumer retains its original machine-local public `fret` dependency path. It is a failing
evidence artifact, not a portable starter or passing workspace target. Do not rewrite the archive
when repairing the API; a repaired source needs a new trial ID and outcome.

The author disclosed accidental `rg` matches from internal test sections, without adopting an
existing solution. Identity/coldness is bounded by the recorded fresh contexts and artifacts;
same-provider Codex agents do not establish different-model independence. `start.json` originally
called the author-proxy identity an evaluator; the parent correction is in the manifest without
altering the original input.

U15a must make the ordinary public composition usable before its facade freeze. S2 also retains
its separately recorded public keyboard-ingress gap. U26 measurement admission, U24a packaged
consumers, and U29 Continue remain open; the lifecycle-only success waives none of them.
