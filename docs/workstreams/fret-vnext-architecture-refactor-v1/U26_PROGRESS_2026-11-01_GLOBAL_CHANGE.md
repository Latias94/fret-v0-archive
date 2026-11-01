# U26: connected global Theme and resize workload

Date: 2026-11-01. Base: `833f2485d6fcb9b32fed7d51fb0646bfbfc9ade6`.
Status: functional acceptance and bounded independent source review PASS. Own-base surface policy
PASS, inherited workstream surface policy FAIL. U26-U29 remain open.

The opt-in `global-change` scenario uses workload version 7 / receipt schema 8. Its fixed
four-request cycle is large Theme, narrow Window, base Theme, wide Window. Initial physical size
is 960x640; the narrow size is 800x560. Both warmup and measured request counts must be multiples
of four. The ordinary final resize/close lifecycle remains outside the steady cycle.

An App-scoped existing THEME Resource supplies the actual Theme. Initial base configuration has
name probe-base, Theme revision 2, font size 13, line height 16, foreground #d7dee9 and surface
#171b24. The large configuration has name probe-large, font size 19, line height 26, foreground
#f4cd82 and surface #34304b. A separate child View's real pointer action updates the same Theme
through update_resource and apply_config, advancing its actual revision once per transition.
No synthetic Resource revision, legacy Theme global, new public API or external mutation drives
the workload. Workbench reads actual Resource fields for root/chrome/row styles. Row heights
are line height plus six (22/32), preserving keys and ordinary mounted-row semantics.
Only this scenario fills each row's inner flex width and separates the bullet/label to the two
edges. Resize must move the right label by the actual width difference. Before execution, this
strengthens the initial left-aligned proposal: clipping a stale wide layout to a narrow target
could otherwise pass unchanged-overlap pixels without proving new UI geometry.

The root and child publish observations only after authoring actual data. They never read those
observations to author or mutate state. Each native request records exact Theme fields, actual
control count and physical size. A resize stamp also requires a strictly newer metrics revision.
One synchronous redraw snapshot belongs only to that redraw's single presented frame, validated
at its matching GPU completion. Later state cannot repair a wrong/missing earlier snapshot.

Before execution, freeze two correctness cycles with independent literal Theme/counter/size
expectations, actual frame N+2, real 960x640/800x560 GPU targets at 1x, changed glyph/row geometry,
same-Theme left-region overlap pixels (x0..480,y80..550), exact 160-pixel right-label relocation,
exact base-wide lower-scene restoration, text resource zero
and consuming close/exit. Renderer references are separate submissions and share renderer/font
common-error limits. These are source/injected/offscreen correctness requirements. Native CLI
surface execution, frozen release timing, full allocation/copy/live sets, remaining workload
rows and U26-U29 are not admitted by the scenario implementation alone.

## Actual source and execution boundaries

The ordinary LocalPanel render block remains exactly the base implementation. The new GlobalPanel
is a separate Entity/View, chosen only for this scenario, and ordinary root/control/row branches
retain their previous styles. THEME is supplied at App startup only when global-change is chosen.
The root explicitly reads it for authored colors and row height; normal kernel environment capture
supplies text font size, line height and control foreground. The root Entity is not updated by
the child action. CPU01 requires exactly one root render after each Theme mutation, establishing
Resource-caused root invalidation separately from the child's own notification.

CPU01 passes three tests, including two full four-request native lifecycle cycles and two focused
ledger cases. Consumer02 passes 115 tests/12 manual skips before the new GPU module is registered.
Required hardware03 genuinely fails at setup frame 2, sample (300,80): the row-top pixel blends
the quad with the underlying surface. Treating every scanline, including antialiased boundaries,
as pure row color is an incorrect reference predicate; no product defect is established there.
V3 compares the original fixed x300 strip through all y80..H-2 scanlines against the independent
literal quads, retaining those boundary pixels and exact equality. Pure-color checks remain at
each row's interior. No tolerance, text crop, hit point, script or product geometry changes.
Hardware04 then passes both cycles; final all-hardware05 passes nine required M4/Metal cases.
Original03 retains its failing outcome and exact source, rather than becoming final PASS.

Four independent Renderer submissions form base/large references at both physical sizes. Literal
text/font configuration, row keys/heights and geometry derive from declared values and independent
font metrics/Taffy rounding rules, never actual UI bounds, state observations or script expected
snapshots. Every fully visible row compares fixed bullet/right-label bands byte-exactly and
requires real ink. The same-Theme resize additionally checks a 160px label translation and exact
unchanged left overlap, rejecting a stale wide UI merely cropped to a narrow target. Base-wide
restoration compares every lower-scene RGBA byte from y80 onward. References share renderer,
font/shaper/metrics and readback implementations, so common errors may agree; this is not an
external font golden. Only solid-color samples allow one transfer-rounding channel value.

These four reference submissions are separate from ten authored lifecycle presentations (initial,
setup and eight requests). Actual RenderFrame sequence N+2, exact SurfaceMetrics revisions/sizes,
completion/readback, no pending input/recovery and final zero Text blobs before target release
are checked. Synchronous present waits for completion; no in-flight retirement or complete GPU
memory proof follows. The native redraw association has source and synthetic ledger evidence;
offscreen behavior is a separate frame-driver execution. Console preflight at
2026-11-01T03:05:52Z remains locked, so no native CLI schema 8 surface export is attempted.

## Affected acceptance

| Parent executed check | Outcome |
| --- | --- |
| Focused CPU/report01 | Three PASS; 38 unselected |
| Early facade/heap02 before GPU module registration | 115 PASS, 12 manual skips |
| Original required hardware03 | One FAIL at the incorrect pure-solid row-edge reference |
| Corrected fixed-literal boundary hardware04 | One PASS on Apple M4/Metal |
| All required fonts/manifest hardware05 | Nine PASS, 33 unselected |
| Final facade/heap06 and unprofiled07 | 115 PASS each, 13 manual skips each |
| Strict all-target owner/consumer Clippy08 | PASS |
| Format09, layering10 and topology11 | PASS |
| Own-base surface12 / inherited workstream13 | PASS / FAIL in 14 inherited categories |
| Debt/ADR/state/skills/teaching/whitespace14-19 | PASS before final document sealing |

No UI/host owner source, toolchain, dependency or bundled-font tuple changes. Previous full
default UI/host/primitives (2,005 PASS) and diagnostics UI (1,816 PASS) results remain historical
exact-owner evidence from the nested-overlay receipt; neither is counted as a new execution here.
Current app consumers, strict owner/consumer lint and required hardware are executed separately.
All Rust builds use Rust 1.92, locked/offline, one build job, disabled incremental and the shared
main target. Only the named fret-ui test/dev debug symbols are omitted. Hardware runs serially;
ordinary acceptance uses two test threads, with no-capture focused checks serializing themselves.

Additional scalar report and optional child-owner storage changes the executable/source cost
tuple even for old scenario versions. No timing, allocation/copy/live-set budget, native OS
input/focus/surface, in-flight release, complete workload/scales or U29 disposition is accepted.

The independent Codex source review finds no confirmed P0-P2 in all fifteen app deltas and
24 necessary supporting files/sections. Its 39 read paths include 36 of the 830 named frozen
inputs plus the app README and two base-identical quad/clip shaders outside that manifest. It
reads no parent execution logs or worker reports and does not attest runtime PASS. Parent checks
all 830 named inputs and all 39 reported review hashes separately; a finite source/build/asset
inventory is not complete external/shader/binary provenance. The reviewer preserves v2/v3 hashes
and the unique boundary-predicate change. All three agents are closed.

The [raw evidence receipt](evidence/u26-global-change-2026-11-01/README.md) retains the prospective
contracts, original hardware03 failure, passing04-11, source-only review and sealed policy checks.
