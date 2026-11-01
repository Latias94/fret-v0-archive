# U26: connected nested-overlay workload

Date: 2026-11-01. Base: `a65a01ec45b8e709c71147c855f20e5657c2afea`.
Status: final separate-View functional acceptance and bounded independent source reviews PASS;
own-base surface policy PASS, inherited workstream surface policy FAIL. U26-U29 remain open.

This opt-in workload adds `nested-overlay` as workload version 6 / receipt schema 7. Existing
scenarios retain their versions. An independent NestedPanel View owns both Dialog states and action/dismiss/close
counters. WorkloadSignals contains observations only; script expectations never author the View.
The ordinary neutral Dialog supplies modal barriers, autofocus, topmost dismissal and trigger
focus restoration. No new public API, focus observer, default keymap or scheduler is proposed.

Before implementation, freeze one 16-request cycle: pointer-open parent, Enter parent action,
pointer-open child, Enter child action, Escape child, Enter restored child trigger, outside child
over the parent action, Enter restored child trigger, close child control, Enter restored child
trigger, Escape child, Escape parent, Enter restored parent trigger, outside parent over the
Workbench setup control, Enter restored parent trigger, close parent control. Each cycle ends
closed with one parent/child action, two parent/three child dismissals and one explicit close per
level. Outside presses must not activate the obscured control or mutate the Workbench scene.

The fixed 320x240 correctness target has parent content at (0,0,240,160), child content at
(0,0,120,80), full-window backdrops and 40-DIP controls. Actual pointer dispatch and GPU pixels
must validate these proposed hit points; an incorrect geometry assumption remains a failed
attempt rather than being silently relabeled. Parent-only and child-only backdrop regions exist.
Two cycles use independent literal state expectations, action-dependent glyph changes, ordered
background/overlap pixels, unchanged closed-frame pixels, actual frame identity and resource-zero
close checks. Native CLI captures state immediately after the delegated redraw and validates only
that frame at matching completion. Later state cannot repair an earlier wrong/missing observation.

This contract does not admit native OS presentation/input, release timing, full memory, arbitrary
overlay geometry or the remaining workload matrix. U26-U29 and the U29 disposition remain open.

## Original failures and owner repair

Compile01 uses a nonexistent root re-export for the dismissal enum; the existing neutral primitive
alias fixes the import. CPU02-03 reach request 2 with only Enter KeyDown. The actual Pressable
contract activates on KeyUp, so the script now sends the complete pair within the same logical
request. CPU04 still fails request 2. Existing FRET_DEBUG_FOCUS_REPAIR diagnostic05 identifies a
zero-width action (height 40), which clears focus. Filling the inner columns makes their controls
use the predeclared definite content sizes. The geometry, controls and logical request count stay
fixed; no new public export, focus observer or weaker expectation is introduced.

CPU06 passes through request 7 and exposes a real outside-dismissal defect: the underlay action is
blocked, but generic outside-focus clearing discards the child's source focus. The next Enter
increments the parent action rather than reopening the child. Strengthened primitive owner07
independently fails with focused ID dialog.parent.action instead of dialog.child.trigger after
outside dismissal. The typed publication-owned modal binding now prevents that default clearing
on success as well as rejection, retaining source evidence for the existing publication trigger
restore order. Legacy layer-interaction hook policy remains separate. ADR 0344 records this
existing focus-order requirement at the pointer/publication boundary.

Owner08 passes all eleven primitive tests and three focused workload/ledger cases. Required
hardware09 passes the new two-cycle nested workload on Apple M4/Metal. Full hardware10 retains
one failure in the old connected-text case: an independent LocalPanel publication now authors
the root (count 5 instead of 4). The newly inserted EitherElement changes LocalPanel's structural
root namespace and forces the selective path to fall back. The final candidate moves the overlay
into a separate Entity/View chosen at entity creation; ordinary LocalPanel::render matches the
base exactly. Existing local-authoring, active-preedit and pixel assertions remain unchanged.
No root-identity exception or broader publication admission is added to make the fixture pass.

## Correctness boundaries

The required hardware fixture uses a complete UI-owned manifest and real queue submission,
completion and texture readback. Initial/setup frames precede the 32 logical requests; actual
RenderFrame sequence for request N is N+2, with exactly one completed readback per request. The
test's absolute two-cycle booleans/counters/reasons are literal values independent of both View
handlers and script expectations. Enter action/reopen outcomes establish behavioral focus; there
is no raw focus observer or external focus golden. Every outside-dismiss frame checks lower
action and scene counters before the next request can hide a mutation.
The final parent control-close has no subsequent Enter assertion; its focus restoration, Tab
traversal, held keys/repeat and press/release spanning different native turns are not proven.

Six separate renderer submissions prepare literal Parent/Child action labels at counts 0, 1 and
2. They compare every pixel in the fixed interior action bands, require real glyph ink and
distinct digit footprints, and release every prepared blob after completion/readback. Actual
glyph pixels and count transitions must match. These six reference submissions are separate
from the 34 authored lifecycle presentations and provide no native input-latency samples.
The reference shares font assets, text metrics, renderer and readback code; common errors can
agree on both sides. Its fixed typography/placement is a differential reference, not an external
raster golden. Solid color samples permit one channel value of transfer rounding, while the
glyph-band and closed-frame comparisons remain byte-exact.

Samples inside overlapping content, parent-only content and outside both content rectangles
distinguish all four declared colors and full backdrops. Parent-closed frames restore every RGBA
byte at y>=80 against the setup image, excluding the upper control/focus region. The lower scene
text count also returns to baseline. Close requires zero renderer text blobs before release,
one target-release acknowledgment, target/renderer destruction and consuming final exit. Present
waits for completion; this does not prove in-flight retirement, OS surfaces, physical scanout,
shared-atlas recovery or complete live sets.

Native schema 7 additionally freezes the complete observation at the single synchronous redraw
boundary. Matching-frame completion validates it before marking the logical request completed.
Wrong/missing observations retain failure while physical completion still consumes its pending
count; a later correct frame cannot repair the old record. Only this scenario allocates its
optional observation cell. Old receipts retain their versions, but the changed executable/source
and scalar FrameSample storage require a new cost tuple even for other scenarios.
Schema 7 association has source and synthetic ledger evidence; the offscreen frame driver tests
behavior/pixels separately. No native CLI schema 7 OS-surface receipt is produced. Sanitized
console preflight at 2026-11-01T02:24:31Z remains locked; system settings are unchanged.

## Acceptance and independent review

All final-candidate named source/build/asset inputs are frozen separately from documentation.
The bounded owner review reads 23 relevant files/sections; the app review reads all 13 app deltas
and ten supporting sections, 23 of 825 named inputs. Both are independent source-only reviews
with no confirmed P0-P2. They do not read or attest parent execution. Parent hash checks separately
cover the full 825-entry inventory and all reported reviewed files. Unlisted external inputs and
executable identity are outside this correctness receipt.

| Parent executed check | Outcome |
| --- | --- |
| Primitive owner plus focused workload/ledger08 | 14 PASS |
| New required nested hardware09, initial v8 | One PASS on Apple M4/Metal; not final-v9 evidence |
| Full required hardware10, initial v8 | Seven PASS, one old connected-text FAIL; preserved |
| Complete default UI/host/primitives11 | 2,005 PASS, one manual skip; owner sources unchanged in v9 |
| Complete diagnostics UI12 | 1,816 PASS, one manual skip; owner sources unchanged in v9 |
| Facade/heap13 and unprofiled14 | 112 PASS each, 12 manual skips each |
| Strict owner/consumer lint15; format/layering/topology16-18 | PASS |
| Final separate-View required hardware19 | Eight PASS on Apple M4/Metal: two fonts, six manifest cases |
| Own-base surface20; inherited workstream21 | PASS; FAIL in 14 inherited categories |
| Debt/ADR/workstream/skills/teaching/whitespace22-27 | PASS at the pre-final-document checkpoint |

Rust 1.92, locked/offline, one build job, disabled incremental and shared target are used throughout.
Only fret-ui test/dev debug symbols are omitted for the named profile; no toolchain, dependency,
font tuple, scanner, rule or surface-policy baseline changes. GPU checks are serial; ordinary
acceptance uses two test threads. Initial errors/failures remain original outcomes and are never
rewritten as final-v9 PASS. No native release performance, complete memory or U26-U29 closure is
claimed.

The [raw evidence receipt](evidence/u26-nested-overlay-2026-11-01/README.md) preserves original
source checkpoints, failed executions, final acceptance, source-only reviews and sealed checks.
