# U26: independent typing state and Unicode pixel oracles

Date: 2026-11-01. Base: `8243d12946eada2073e480a2ed3d52c980da4fdf`.
Status: bounded implementation, affected functional validation and source review PASS.
Own-base surface policy passes; inherited workstream surface policy remains FAIL. No U26-U29,
native OS text-client, surface-presentation, complete text-pixel or cost admission is claimed.
The [raw receipt](evidence/u26-typing-oracles-2026-11-01/README.md) retains original failures,
source snapshots, independent review, commands and exact execution outcomes.

The existing typing-ime script freezes eight portable requests and corresponding-frame committed
draft/mirror/edit-count checks. This slice leaves that script, its expected values, workload and
schema unchanged. It adds independent evidence through existing UI and GPU owners, with no new
public observation API or raw context. Prospective input/oracle/font records precede execution.

## Independent owner state

One new UI publication test executes two complete cycles on the same retained editor. Actual
base/composed buffers, directed UTF-16 selection, marked range, composing flag and length are
compared with independent literals after every request. Each request has its own TickId; commit
and its echo share a tick. Accepted edits advance the existing publication/layout/paint path;
other steps paint current state without forced authoring. Editor identity, current head and
handler binding remain exact. Normalized platform range queries must not change the direction
or the rest of the snapshot. Explicit close retains the existing cleanup checks.

Selection and marked offsets below are UTF-16; input SetTextSelection offsets remain the script's
UTF-8 bytes. Each cycle starts/ends empty. Edit counts add four in cycle two. These expectations
never author the model or derive from actual editor output.

| Step | Base / composed view | Directed selection | Marked | Edits |
| --- | --- | --- | --- | --- |
| Type | a😀z / a😀z | (4,4) | none | 1 |
| Reverse selection, Shift+Right | a😀z / a😀z | (4,3) | none | 1 |
| Preedit 文 and sentinel | a😀z / a😀文z | (3,4) | (3,4) | 1 |
| Commit 文 and echo | a😀文 / a😀文 | (4,4) | none | 2 |
| Preedit 候 and sentinel | a😀文 / a😀文候 | (4,5) | (4,5) | 2 |
| Cancel | a😀文 / a😀文 | (4,4) | none | 2 |
| Ordinary ! | a😀文! / a😀文! | (5,5) | none | 3 |
| Clear | empty / empty | (0,0) | none | 4 |

The paint-published snapshot must equal the live editor snapshot, with finite positive cursor,
viewport and clip rectangles contained in the real editor bounds. TrackedServices supplies
synthetic 80x20 text metrics. This proves owner state and geometry consistency, not exact real-font
widths or caret/selection pixels. An incorrect in-bounds real-font caret could pass containment.

## Unicode fonts and differential pixels

A new required-hardware case drives the unchanged script twice through the actual Workbench,
native lifecycle and complete Window manifest to an offscreen GPU texture. A second Window
authors literal a😀z, a😀文 and a😀文! rows independently of Workbench signals, listeners and
script expected snapshots. Each corresponding mirror band must match every literal pixel.
Its interior static background supplies the empty reference. Nonempty reference bands remain
at y120/160/200, and empty uses y80..120, all away from the root viewport edge.

Preedit requests require marked-color ink across at least six scanlines; commit, cancel and
other non-preedit steps require its absence. The second preedit visibly changes the field from
the committed state. Chrome and the rows outside the editor/mirror bands stay unchanged. Every
submitted frame rejects missing font glyphs. Exact frame, release, target, renderer and text-blob
counts survive isolated close and consuming final exit: 19 Workbench frames and two reference
frames. Two cycles are 16 requests inside one registered test, not 16 reported tests. The prior
ASCII/preedit branch remains a separate test and preserves its event/assertion sequence.

The explicit bundled profile is now `probe-ui-cjk-emoji-v1`: the existing six default faces plus
existing CJK-lite and emoji bundles, eight faces/six families. System fonts stay disabled; common
fallback order is Noto Sans CJK SC then Noto Color Emoji. The fixed-character preparation test
requires zero missing glyphs, and the retained U+0378 negative control still rejects. Family
allowlisting checks identity, not repertoire; startup resolution is bounded, not a trace of every
later request. The eight asset hashes are part of the named input manifest.

Those asset payloads total 17,211,416 bytes, adding 15,801,492 over the six-face tuple. Runtime
font injection/loading changes apply to explicit bundled mode. The dependencies also change the
probe's build inputs when the flag is omitted. Asset sums are not measured executable size, RSS,
cache residency, startup time or frame cost. Historical default-subset receipts keep their original
source/font tuple and cannot act as matching controls. Sampling and all cost budgets are unchanged.

## Original outcomes and final validation

Initial01 does not compile: the new literal fixture passes an iterator to static children. No
font test executes. Tests-only v2 switches to existing keyed children. Actual02 then genuinely
fails the original six-face tuple: all five fixed typing strings have missing glyphs, ten total,
on Apple M4/Metal. Keep that source and result as failed; it is not a full GPU-cycle verdict.

Offline metadata03 with no-deps succeeds without changing the lock. Full offline metadata04
resolves exactly two existing-local edges for CJK/emoji. All 1,029 package versions, sources,
checksums and other package blocks remain unchanged. V3 implements the eight-face tuple.

Hardware05 runs seven tests: six pass, one fails. Both font tests and four existing manifest
cases pass. The new cycle fails 322 empty-reference pixels at its last two rows: y240..280
reaches the root edge, unlike the consumer's interior y120..160. V4 corrects only that invalid
reference crop to the interior static spacer; no renderer, script, expected text/edit value,
font production or UI test changes. This is not a declared framework text defect. Preserve05.

| Final executed check | Result |
| --- | --- |
| Required hardware06 | Seven PASS on Apple M4/Metal: two fonts, five manifest cases; 27 unselected |
| Complete default UI07 | 1,807 PASS; one original manual layout-evidence skip |
| Complete diagnostics UI08 | 1,816 PASS; the same manual skip |
| Complete facade/heap probe09 and unprofiled probe10 | 109 PASS each; 11 manual cases skipped each |
| Strict all-target owner/font/consumer11 and diagnostics UI12 | PASS |
| Affected format13, layering14 and topology15 | PASS |
| Own-base surface16 | PASS against this slice's base |
| Workstream surface17 | FAIL in 14 inherited categories; no scanner/rule/baseline waiver |
| Debt18, ADR19, workstream20, skills21, teaching22 and whitespace23 | PASS |
| Sealed own-base24 / inherited25 | PASS / unchanged 14-category FAIL |
| Sealed debt26, ADR27, workstream28, skills29, teaching30, whitespace31 | PASS |

The new UI state function executes all 16 requests in both complete UI configurations. Hardware06
executes its separate two-cycle test with actual submission/completion/readback. Ordinary consumer
runs skip manual hardware cases; those skips do not replace the explicit hardware06 execution.
All 819 named source/build/asset inputs and five changed snapshots match after final06-15.

## Source custody and remaining boundaries

The independent v4 Codex source review finds no confirmed P0-P2 in its inspected scope, retains
the v3/v4 hash comparison and reads no parent runtime results. It verifies the inspected current
subset and all eight font assets, not every current input in the manifest. Parent execution is
separate. The UI worker edits one test file and runs no tests. All agents are closed.

Marked-color ink does not independently identify 文 versus 候 contours, underline endpoints or
caret/selection pixels. The literal Window shares renderer/font implementations, so common
shaping errors can agree. Synthetic UI geometry does not close real-font geometry. These tests
strengthen separate evidence seams; the complete text-state/geometry/pixel row remains open.

Cargo is serial on Rust 1.92, locked/offline except the named offline metadata resolution, with
the shared target, one build job, disabled incremental compilation and two test threads (hardware
one). Only fret-ui test/dev debug symbols are omitted. Named input custody is not exhaustive
external-input, toolchain/build, binary, allocation/copy/live-set or performance attestation.

A sanitized native-console preflight at 2026-11-01T01:12:35Z still reports locked. No repeated
same-state native surface or physical input-method/candidate trial runs here. Offscreen completion
is neither native surface presentation nor physical scanout. Exact preedit/caret/selection pixels,
live OS behavior, full release/memory campaigns, packaged cold authors and U29 remain open.
