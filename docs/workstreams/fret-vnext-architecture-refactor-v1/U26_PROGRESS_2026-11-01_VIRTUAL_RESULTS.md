# U26: fixed-visible-row virtualization workload

Date: 2026-11-01. Base: `1c0e1a4b9db373727d1622bea4a173e0e66e3dd4`.
Status: bounded virtualization correctness and selected-profile affected acceptance PASS. The
retained opt-level=0 eight-root host stack failure and inherited surface-policy failures remain
open; U26-U29 are not complete. Final source/document checks pass in their stated scopes.

The opt-in virtual-results workload uses version 9 / receipt schema 10. It distinguishes logical
data count 100/1,000/10,000 from physically authored/mounted rows. A fixed 440-DIP viewport at
y120..560 contains twenty 22-DIP rows, requested overscan two and keep-alive zero. The ordinary
placement-owned VirtualList renders rows; no manual slicing or full static row construction is
used. A separate child Entity owns the list and its immutable complete keys/items revision.
The authoring key validation and any O(N) indexing remain measured costs, not a promised O(1) path.

Before implementation, freeze an eight-request cycle: wheel down 220, local panel edit while
scrolled, End control, wheel up 220 from the end, Start control, wheel down 220, another local
panel edit, wheel up 220 to the start. True portable inputs and existing scroll-handle commands
drive every transition. Expected offsets are 220,220,N*22-440,N*22-660,0,220,220,0. Panel edits
advance twice per cycle. Chrome/setup/local-panel occupy y0..80; End/Start controls occupy y80..120.
The native correctness target is 960x640 at 1x; visible count stays fixed across logical scales.

Startup may need bounded extra setup frames after the first final viewport is known. Every such
frame stays in accounting before admitting steady requests. Each requested frame must then carry
its own frozen scroll/extents, actual row-builder indices and panel count at matching completion;
later state cannot repair a wrong/missing earlier frame. Observed constructed indices must be
contiguous/unique, bounded independently of N and cover the twenty intended visible rows. They
are row-construction evidence, not a raw committed-product identity snapshot. GPU pixels and
actual mounted/frame work independently check the realized output and cost boundaries.

Two cycles at all three scales require real glyph/window references, scroll translation/clipping,
round-trip pixels, no hidden all-row construction, target/resource release and consuming final
exit. Current owner work, keys, source storage, heap/renderer counters remain uncensored. This
correctness slice does not admit native OS surfaces, release costs, full memory, lifecycle/recovery
or a U26-U29 disposition.

## Preserved failure and correction checkpoints

CPU01 executes two report tests successfully but rejects N=100's first steady wheel request.
Offset is already 220 while actual row callbacks remain 0..19; the frame must cover 10..29.
The published event path only notifies paint and waits until prepaint to invalidate placement,
which misses the lifecycle driver's publication phase. The correction obtains the authenticated
current VirtualWindow product and queues its exact publication/placement during consumed input.
Legacy retained/non-retained routing remains unchanged; no event-time row construction is added.
CPU02 then passes all three tests, including all sixteen requests at each logical scale. Each
scale takes three setup/initial frames, mounts at most 57 records and constructs 265 rows total.
These are actual observed callback/mounted counts, not complete key/allocator or timing costs.

Hardware03 runs the unchanged strict v3 pixel oracle. N=100 completes both cycles; N=1,000's
End request has correct observed offset and callback range but differs from the literal reference
at 26 pixels, first channel delta one. Hardware04 reproduces that failure using the existing text
dump. The common first glyph has min-y 122.729004 at the start and 122.728516 after the large jump.
Diagnostic filenames reuse per-Renderer frame numbers; the retained three final N=1,000 dumps
support this coordinate observation, not a complete chronological or performance claim.

Candidate v4 forms the ordinary Text baseline in a local existing scene transform. The content
translation can then cancel scrolling before the fractional baseline is added, instead of rounding
the baseline into a large f32 content coordinate first. This adds a PushTransform/PopTransform pair
per ordinary Text op and changes the executable/scene cost tuple. StyledText, text editors and
arbitrary primitive coordinates receive no new general precision guarantee. In focused05 the
strict hardware and original three probe tests pass. The two new owner tests incorrectly inspect
the vertical receiver's inactive `viewport_w` as though it were the full viewport. V5/v6 attempt
explicit column/stack geometry but retain that mistaken predicate; they still fail. The final
v7 fixture checks the exact 640x195 laid-out node bounds and active-axis receiver height 195.
The receiver intentionally stores only its scroll axis; a zero inactive-axis field does not mean
the layout has zero width. Earlier descriptions attributing this to a bare Fragment are incorrect.
The now-unneeded extra per-list column is removed. Exact membership/offset/input assertions remain.

Independent v3 source review identifies one P2: native callbacks could exhaust the sixteen-setup-
redraw budget before any new frame. V5 records the frame identity after which a setup redraw is
requested and waits for a later completed frame before another attempt. The global timeout still
bounds a missing redraw. A repeated-callback identity regression accompanies the change. This
does not add steady request retries or change any pixel expectation. Independent v4/v5 supplements
find no additional confirmed P0-P2 and resolve the startup finding by source inspection. V6/v7
test-only supplements find no new confirmed P0-P2 and explicitly correct the inactive-axis
interpretation. The identity guard unit test does not execute real native callbacks; the owner
tests prove exact scheduling and one normal publication's membership, not physical sibling reuse.

Default owner07 executes 2,007 tests: 1,995 pass and twelve fail. Ten failures are existing tests
that assume Text has no local scene transform; two are the mistaken receiver-axis predicate.
V6 extends exact container/repair-clip/physical-oracle operation comparisons with transform pairs
and full matrix equality, and the shared-handle wheel test counts the exact -20px scroll transform
while retaining independent per-placement offset assertions. Focused19 passes those 24 existing
tests and retains the two fixture failures. V7 corrects that evidence projection and passes both
owner tests in20, including exact input-time invalidation and unchanged in-window/clamped input.
No production Rust changes after v5: only five test paths differ in final v7. Complete default and diagnostics UI both pass with fret-ui opt-level=0; earlier optimized
failures and hardware observations retain their original build tuple.

Default owner21 with fret-ui opt-level=0 passes all 1,818 UI tests, 177 host tests and eleven
primitive tests, but the eight-root host default-stack case aborts with stack overflow. The entire
command remains FAIL (2,006 PASS/one FAIL/one manual skip), not reclassified as a complete pass.
The same host test passes in owner07 under the repository's default opt-level=1. Complete
diagnostics UI22 also passes all 1,818 tests with one manual skip. Complete host/primitives31 under
default optimization passes all 189 tests, no skips, including the eight-root case. The
profile-sensitive stack limitation is a real retained result, separate from the unchanged ordinary
production code between v5 and v7.

## Executed hardware accounting and uncensored work

Hardware06 on the frozen v5 source passes all twelve bundled-font/native-manifest hardware cases.
The new case completes sixteen requests per scale at 100/1,000/10,000 logical rows. Every scale has
three initial/setup frames, nineteen actual lifecycle Renderer calls/completed readbacks and
nineteen separate readback-copy submissions. Eight independent literal Renderer submissions and
eight separate copy submissions run once before all lifecycles. No reference redraw is hidden
inside a requested lifecycle frame. Every scale reaches release acknowledgment, zero live text,
one target/renderer drop and consuming final exit. Total actual UI frames are 57, separate from
the eight references.

Every scale observes at most 57 mounted records and 265 row constructions across the entire run.
The first wheel and End each construct twenty rows and still rebuild 57 frame records through the
current full-root fallback; the intervening local edit constructs no rows and reports no full-root
rebuild. These three request kinds each assemble 139 scene ops with 85,260 logical Arc payload
bytes, encode 21 quads/24 texts/50 stack ops and request 40,336 named geometry-write payload bytes
in the fixed workload. Full-encoding misses and upload work remain visible even for the local
edit. Requested overscan is two; these observed constructed windows contain twenty rows. Complete
immutable key validation remains O(N); bounded mounted rows do not establish constant total work.
Arc and write payload counters are neither allocator totals nor complete CPU/GPU memory traffic.

Console preflight at 2026-11-01T04:34:10Z reports a locked session. No native CLI schema 10
OS-surface receipt, physical-input journey, release timing or complete memory result is admitted.

## Parent-executed acceptance and review

| Check / frozen source scope | Outcome |
| --- | --- |
| CPU01, original v1 | FAIL on first wheel; two report tests PASS |
| CPU02, input invalidation v2 | Three PASS, all three scales/two cycles |
| Strict hardware03 and diagnostic04, v3 | FAIL on N=1,000 End glyph pixels; both retained |
| Focused05, local Text v4 | Hardware plus three probe tests PASS; two new setup predicates FAIL |
| All required hardware06, v5 | Twelve PASS, 39 unselected |
| Complete optimized default owners07, v5 | 1,995 PASS/twelve FAIL/one skip; old scene assertions plus new test predicate |
| Focused19, test-transform v6, fret-ui opt-level=0 | 24 PASS/two new predicate FAIL |
| Exact input-owner20, final v7, fret-ui opt-level=0 | Two PASS |
| Complete default owners21, v7, fret-ui opt-level=0 | 2,006 PASS/one eight-root host stack abort/one skip; command FAIL |
| Complete diagnostics UI22, v7, fret-ui opt-level=0 | 1,818 PASS/one skip |
| Complete default-optimization host/primitives31, v7 | 189 PASS/no skips, including eight-root case |
| Both consumer configurations09/10 | 121 PASS/16 manual skips each |
| Strict owner/consumer lint11, diagnostics owner lint32 and format12 | PASS |
| Layering13, topology14, own-base15/24/34, retained-debt17/26 | PASS |
| Inherited workstream surface16/25/35 | FAIL in the unchanged fourteen categories |
| ADR/state/skills/teaching and whitespace37-41 | PASS after final narrative sealing |
| Final input/review custody23/33 | PASS: 842 named inputs, 26 Rust deltas, 150 version snapshots |

Five independent source reports retain the original P2 and its source-level resolution, with no
additional confirmed P0-P2. Parent verification separately authenticates all 60/24/14/20/13 recorded
review reads. These counts include metadata and repeated supporting paths, not that many unique
production files. The v7 supplement corrects the prior inactive-axis interpretation explicitly;
historical reports are retained. The implementation and review agents are closed.

Cargo is serial, one build job, Rust 1.92, locked/offline, incremental disabled, shared target.
UI test/dev debug symbols are omitted; focused19/20 and complete21/22 additionally set only
fret-ui opt-level=0. Required hardware and consumer/host checks retain default optimization.
No dependency/toolchain/font/rule/scanner change or changed budget is used to obtain a pass.
Finite source/read custody does not prove complete external/shader/binary provenance, and source
review is separate from the parent-executed runtime outcomes.

The [raw evidence receipt](evidence/u26-virtual-results-2026-11-01/README.md) retains the exact
contract, seven source versions, original failures, actual work/readbacks and source-review reports.
