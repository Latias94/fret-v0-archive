# U26: connected typing/IME probe requests

Date: 2026-11-01. Base: `4e6374e749a08b17f9d045bd27903b3eb4fe0505`.
Status: bounded implementation, functional verification and source closure complete.
The inherited workstream legacy-surface gate remains FAIL. The
[raw receipt](evidence/u26-typing-ime-2026-11-01/README.md) retains the initial checkpoint,
P2 source finding, exact strengthening and final verification limits.
This is not U26-U29, native OS input-method, surface-presentation or cost admission.

The existing connected Workbench has a View-owned single-line draft and authored mirror.
The native CLI does not yet drive it. This slice adds only an opt-in `typing-ime` scenario
through the existing exact-Window portable input queue and request/frame ledger. It does not
invent a native text-client callback attachment or expand ordinary authoring authority.

After normal child-panel creation, one setup click focuses the field at logical y=100. Each
cycle starts and ends with an empty draft, preserving bounded content across repetitions:

| Step | Queued input | Expected committed draft | Cumulative edits in cycle |
| --- | --- | --- | --- |
| Type | TextInput `a😀z` | `a😀z` | 1 |
| Reverse selection | SetTextSelection anchor=6, focus=1; Shift+Right | `a😀z` | 1 |
| Compose | Preedit `文`, cursor=(0,3); ordinary TextInput `uncommitted` | `a😀z` | 1 |
| Commit | Commit `文`, then matching TextInput `文` | `a😀文` | 2 |
| Compose for cancellation | Preedit `候`, cursor=(0,3); ordinary TextInput `uncommitted` | `a😀文` | 2 |
| Cancel | Empty Preedit with no cursor | `a😀文` | 2 |
| Post-cancel input | TextInput `!` | `a😀文!` | 3 |
| Clear | SetTextSelection anchor=0, focus=9; Backspace | empty | 4 |

Coordinates are UTF-8 byte offsets. The reverse selection and Shift+Right must leave only `z`
selected for the later commit; matching text echo must not add a second edit. Preedit must not
change committed model/mirror values, and active composition must consume the following
`uncommitted` ordinary input without an edit. Merely ignoring Preedit cannot satisfy that
assertion. Ordinary input after cancellation must be accepted.
Warmup and measured request counts are each multiples of eight; the predeclared 120/600
sampling targets remain unchanged. Input time starts before enqueue, one request at a time.

The corresponding-frame oracle freezes actual model-observation, authored mirror and edit count
immediately after the delegated synchronous redraw. Only a single presented frame from that
redraw may receive it. GPU completion must validate that frozen frame against its own request;
later model state cannot repair an earlier missing/wrong observation. Failed semantic validation
still accounts physical GPU completion but leaves that request incomplete and records failure.

This is a committed-state oracle. Directed selection and composition/cancellation are checked
through later behavior, not independently inspected editor snapshots. Native IME session/caret
requests, marked ranges, glyph shaping and pixels retain their separate source/owner/offscreen
evidence; live OS callbacks and candidate placement remain unexecuted. Version 5 / schema 6
belongs only to this new scenario. Older scenarios retain their versions, and earlier receipts
are not same-source performance controls after shared probe changes.

## Execution and source scope

The prospective contract records the initial eight-request sequence before implementation.
Initial01 passes six focused owner/accounting tests; complete facade/probe02 and03 each pass
109 tests with nine manual cases skipped. Strict04, format05 and four required M4/Metal06
cases pass. A later parent audit notes that unchanged committed state alone could also pass if
Preedit were ignored. Both preedit requests gain an ordinary-text sentinel that active composition
must consume. No request is added and no expected draft/mirror/edit count changes. Initial source
and all results remain a pre-strengthening checkpoint, not final acceptance of the revised script.

Final07 passes all six focused tests. The actual connected lifecycle journey executes two full
cycles through real publication/layout/input/frame/close ownership with an injected renderer and
null text services, checking all 16 step outcomes after its existing independent-publication
regression. It does not inspect native editor internals or render glyph pixels. Three added
accounting tests check matching completion, wrong/missing snapshots that a later correct redraw
cannot repair, and setup focus without a typing observation; the wrong/missing test contains
four variants, not four separately reported tests. Existing scroll/resize accounting is preserved.

The independent orchestration review records SRC-01 (P2) against the initial script: its expected
committed trace can accept ignored Preedit. It confirms the parent's same recorded observation;
the original report remains unchanged. A separate minimal v2 closure verifies both sentinels,
unchanged expectations and the exact final script hash, closing SRC-01 in source. The separate
report-consumer review finds no confirmed P0-P2 within its three-file scope. Neither review runs
tests or reads parent command logs. The report source is identical in v1/v2; the orchestration
review's original hashes and later typing-only closure remain distinct from executed evidence.
Its mirror signal is an authored value, not an independent retained-tree/glyph/pixel readback.
The typing negative test adds a later correct redraw after the earlier callback has failed;
the complementary callback order is source-covered and present in the existing scroll test,
not a second added typing-specific runtime test.

| Final check | Outcome |
| --- | --- |
| Focused07 | Six PASS; 26 tests unselected |
| Facade/heap-profile probe08 | 109 PASS; nine manual cases skipped |
| Facade/unprofiled probe09 | 109 PASS; nine manual cases skipped |
| Strict owner/consumer Clippy10 and probe format11 | PASS |
| Required native-manifest hardware12 | Four PASS on Apple M4/Metal; existing offscreen pixel oracles |
| Own-base surface13 vs `4e6374e749` | PASS; no counted growth |
| Workstream baseline14 | FAIL in 14 inherited categories; no scanner/rule/baseline waiver |
| Layering15, topology16, ADR17, workstream18, skills19, teaching20, retained debt21, whitespace22 | PASS |

`final-local-inputs-v2.json` names 793 local source/build inputs and seven changed Rust snapshots.
All match after execution. Its v1-to-v2 Rust delta is only the two sentinels in typing.rs; reporting,
native orchestration and existing owners remain exact. Document snapshots are separate. This is
named local custody, not exhaustive external-input, final binary or performance attestation.
Cargo runs are serial with Rust 1.92, locked/offline dependencies, the shared target, disabled
incremental compilation, one build job and two test threads (one for GPU). Only fret-ui test/dev
debug symbols are omitted for storage. Expected/observed snapshot storage and validation remain
probe overhead, including an optional report slot on the older scenarios.

The sanitized current console preflight still reports locked. No new native OS-surface attempt,
CLI event-loop execution or live input-method request/candidate observation is made in this slice.
Offscreen12 revalidates the existing four pixel/lifecycle oracles, not this eight-step native CLI
or its Unicode glyphs. The full text-state/geometry/pixel row, actual native presentation, complete
release/copy/allocation/live-set campaigns, packaged cold authors and the U29 decision remain open.
