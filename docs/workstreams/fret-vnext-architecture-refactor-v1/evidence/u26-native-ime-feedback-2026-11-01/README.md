# Present-bound native IME feedback — 2026-11-01

Base: `1a9a88748bc414c3ad45c3860fdc0da2cc4782ba`.
Outcome: **bounded implementation, functional verification and source closure PASS;
legacy-surface policy FAIL**. No U26-U29 or live OS text-client/IME/presentation completion.

Archive: `raw-validation.zip`, 277 entries, 1,219,974 bytes; SHA-256
`ee483e34d43bd46aaeeca2f27a7543244c1bf74376ed263890ce0bf831014530`. ZIP CRC and every content entry’s byte length/SHA-256 match the embedded
archive manifest. All 45 recorded command outcomes remain included, including 14 failures.
The [progress receipt](../../U26_PROGRESS_2026-11-01_NATIVE_IME_FEEDBACK.md) records the
owner boundaries, original failures, exact corrections and remaining obligations.

Current paint produces code-free focused text identity and finite positive logical caret
geometry beside the scene directory. Existing lowering provenance may preserve stable equality
across ordinary publication; fallback identity is publication-local, never a matching test ID.
The native target exposes feedback only after successful matching presentation. Exact logical
Window, publication, renderer binding and metrics plus pending-input fences precede consumption.
The retained Window sends cursor-area-only requests after lifecycle Application borrows end.
Successful requests alone commit deduplication state, and platform errors remain observable
without becoming Runtime faults. No surrounding text or OS range-query/replace client is added.

Renderer-only rebind preserves an applied same-logical-Window session and waits for fresh present.
Blur/close/shutdown/recovery retain explicit Disable priority. Initial draft code and ADR0012
said rebind disables; the later parent architecture audit prospectively revises that rule using
ADR0338's renderer/logical-Window distinction. Run20 genuinely fails with `[Disable]` under the
new continuity regression. The correction changes only that branch to WAIT. Original review
and initial-draft results are not rewritten as proof of the new contract.

| Executed check | Outcome |
| --- | --- |
| Complete default07, before rebind correction | 3,044 PASS: UI 1,805, Runtime 1,095, native 144; one manual UI case skipped |
| Diagnostics UI08, unchanged by correction | 1,814 PASS; one manual case skipped |
| Final focused21 | 13 PASS: ten request-protocol and three concrete owner cases |
| Final complete native22 | 145 PASS, zero skips |
| Final facade/heap-profile probe23 | 106 PASS; nine manual cases skipped in this suite |
| Final strict24 and affected format25 | PASS |
| Required native-manifest hardware26 | Four PASS on Apple M4/Metal; offscreen targets |
| ADR31, workstream32, skills33, retained debt35, layering39, topology40, teaching41, final document42-45 | PASS |
| Final own-base legacy delta37 | FAIL: UI 2,138→2,139 and docs 82→83; one internal type use and one alignment-document type mention |
| Workstream baseline38 | FAIL in 14 existing growth categories; UI 2,112→2,139; no scanner/rule/baseline waiver |

Runs01/04 fail a new fixture's expected Update because null text services have zero glyph
advance. A four-DIP real layout transition after editing keeps the strict geometry-change/Update
and no-session-reset assertions. Run05 then fails a second fixture's focus injected before
initial layout; doing the first failed render's actual layout before the click corrects only
the fixture. Focused06 passes all 12 then-existing cases. Both failures and source snapshots
remain retained. Production admission and request semantics are not relaxed by those fixes.

Final-policy27-30 and teaching34 mistakenly use system Python 3.9 and stop on missing tomllib
or zip(strict=True), before executing the intended gates. Runs37-41 repeat only those checks
with the existing Python 3.14. These interpreter failures, original argv/streams and actual
surface-policy failures are distinct; no gate implementation changes.

The first bounded six-core source review and the narrow rebind follow-up find no confirmed
P0-P2 in their respective source scopes. Neither runs tests or attests OS behavior; the latter
does not read validation21. Parent logs and the closure ledger supply runtime results separately.
The active-preedit case enqueues Enabled/Preedit but does not inspect a marked UI snapshot.
Its ack-only empty-request assertion also depends on equal-geometry deduplication; the inspected
feedback invalidation/getter/present gates supply that source evidence. There is no new
shutdown/recovery or pending-rebind blur/close runtime regression.

All 791 named local source/build inputs and 14 changed Rust/ADR snapshots match after final
execution. Final document snapshots are separate. The v1-to-v2 delta contains only the native
rebind branch, shared mock render mode, owner fixture and prospective ADR0012 revision.
This is scoped local custody, not exhaustive external-input, final binary, complete agent-command
or performance attestation. Rust 1.92 Cargo runs are serial, locked/offline, share target, disable
incremental compilation and omit only fret-ui test/dev debug symbols. These additions remain
total frame cost; earlier receipts are not same-source controls or a frozen timing baseline.

Recording sinks and injected focus/events/renderers do not prove live OS candidate placement,
callback timing across Redraw, spontaneous IME transitions, native pointer acquisition or OS
surface presentation. A sanitized console read reports locked and is not an IME/surface result.
The typing CLI, complete workload/cost/copy/allocation/live-set campaign, packaged cold authors,
legacy debt and the U29 decision remain open.
