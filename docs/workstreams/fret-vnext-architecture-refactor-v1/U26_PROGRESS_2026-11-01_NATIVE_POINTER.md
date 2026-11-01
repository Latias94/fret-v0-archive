# U26: native mouse ingress and ordered metrics

Date: 2026-11-01. Base: `e3e12e2768a117549c0ee267f11d0ea6315e0eae`.
Status: implementation, affected functional validation and bounded source closure PASS.
Own-base and inherited legacy-surface policy remain FAIL.
No U26-U29, actual OS mouse/IME/surface or performance completion is claimed.

Before this slice, the vNext native owner accepted keyboard/focus/IME and metrics but ignored
native mouse events. Portable injected clicks could not prove that translation. This slice uses
the existing exact-Window queue, ordinary admission and later frame drain; author handlers do
not run while translating native callbacks.

One logical mouse stream uses PointerId(0) per Window, merging physical mice. Mouse Enter/Move
and left/right/middle button sources are recognized. Touch, pen, unknown sources and extra
buttons remain outside this connection, as do raw device motion, OS capture and cross-Window
drag/drop. Button callbacks use their own physical position without requiring a preceding Move.
All positions are divided by their admitted f64 scale before narrowing to finite f32 DIP;
negative/outside coordinates remain valid. Invalid numeric payloads request recovery before
translation state or queue mutation, rather than silently losing a held-button release.

The adapter retains physical position, held presses and completed-click metadata only. It uses
the existing six-DIP slop and 500ms multi-click interval, with a deterministic time input for
unit tests. Duplicate Down and unmatched Up emit nothing. A drag excursion remains non-click
even after returning to its start; a failed click resets that button's click sequence. Mouse
chords retain independent three-button state. Scale changes preserve held presses but invalidate
click qualification/sequences, preventing a changed geometry basis from inventing a click.

Leave emits the existing LeftWindow cancellation with the pre-clear button snapshot and valid
reported/last-known optional position, then clears all pointer state. The first draft assumed
that host reset plus WindowFocusChanged(false) released UI custody. A later source audit and
genuine run02 disprove the required explicit cancellation path: only Down and focus arrive.
The corrected contract adds `PointerCancelReason::WindowBlurred`, queues that cancellation
before the single focus event, and then clears host state. The UI uses its existing generic
hover/press/capture cancellation; blur is not mislabeled as LeftWindow. Repeated cancellation
is harmless. OS capture and release delivery beyond Window lifetime remain separate obligations.

The same run02 genuinely records a returning mouse drag activating a Pressable (three activations
instead of two). The UI previously checked `is_click` only for touch. The correction requires
`Up.is_click` for mouse focus-on-release and activation as well. Core cancellation vocabulary and
the frozen diagnostics label receive the exact new reason; no old compatibility API is added.

Wheel uses the last valid physical mouse position, reprojected at the admitted scale; no known
position means no wheel output. The existing desktop 20-DIP line increment is explicit. Physical
pixel deltas divide once by scale. Both axes and signs are preserved; all finite nonzero deltas
are forwarded regardless of native wheel phase, without coalescing. Wheel phase does not cancel
mouse-button capture. Modifiers reuse the keyboard adapter's normalized AltGr-aware snapshot.

During renderer rebind, backend metrics still coalesce to the latest valid update. Portable
metrics events now enter the existing input queue when each native callback arrives, before a
later pointer converted with that admitted deferred geometry basis. This preserves input/metrics
order without raw-event storage. Frames still wait for exact renderer acknowledgement. Applying
the last renderer metrics at acknowledgement must not append a duplicate portable barrier.
Invalid deferred geometry fails before changing deferred state or enqueueing input. Close drops
the queue without executing it; stale/closing/recovery-fenced callbacks do not mutate adapters.

Required verification includes adapter geometry/button/click/wheel/cancel cases; actual native
WindowEvent values through concrete lifecycle/core to the controlled field and IME recording
sink; leave/blur cleanup; exact Window/generation and sibling isolation; and held input across
deferred DPI/rebind with ordered portable barriers and no duplicate acknowledgement event.
Injected events/renderers and recorded requests remain distinct from live OS evidence.

Run23 adds and genuinely fails a relative-layout case: the initial native footer click succeeds,
but resize followed immediately by a click at the footer's new position leaves one activation
instead of two. The native input port had not used the existing input-layout entrypoint. Run22
mistakenly selects a nonexistent test name and executes zero tests; it is not a correctness
verdict. Both command/results and the pre-repair source remain retained.

The geometry correction keeps two small per-target values: consumed input geometry and last
layout geometry. Only a pointer whose geometry differs prepares the existing current-publication
input layout. Rendering records its own geometry without overwriting the queued input basis.
Scale callbacks queue both scale and derived logical size; the existing bounded packet cut
finishes that adjacent pair before the next turn. Renderer acknowledgement still queues nothing.
The footer regression is strengthened with queued clicks through several resize/DPI layouts
while rebind is pending, returning to the original renderer metrics before acknowledgement.
Backend coalescing cannot erase those intermediate input layouts. These new assertions and the
budget-boundary case were unverified when introduced; the earlier fixed-field tests did not
establish their result. No new public authoring context, raw-event queue or callback owner
is added, and ordinary unchanged pointers receive no new whole-product inventory pass.

Run24 executes 48 focused cases: 46 pass and two fail. The footer remains at one activation;
the new budget fixture also incorrectly includes the rebind acknowledgement redraw when
requiring one tail redraw. Its dispatch-three/pending-one assertions already pass. The fixture
now separately consumes and requires the acknowledgement notification before driving the input
turn, retaining the exact one-tail-redraw requirement. No production notification deduplication
or tolerance is added.

Existing bounded Taffy dump25 confirms final solved geometry but does not resolve the input
failure. A temporary phase-local node diagnostic26 records the actual mismatch: requested
320x400 root bounds coexist with a 320x200 child Column and footer at y=160. The manual clean
geometry helper proves width changes while preserving child height, but engine propagation
called it for a height transition. The correction rejects that width-only shortcut when height
changes, using existing freshly solved geometry or normal layout. A direct UI regression requires
the footer at height-40 through 200->400->100->200 without rerendering. The temporary diagnostic
is removed after terminal execution and the file matches its pre-diagnostic snapshot exactly.
Its original full source/log remains separate from the final candidate; no diagnostic walker or
new inspector is retained. Height-corrected run27 passes all 12 concrete native lifecycle cases,
including the footer at its resized position and four intermediate-layout clicks during rebind.
Complete default04 subsequently passes 3,225 tests: core 147, UI 1,806, Runtime 1,095 and native
host 177. One manual UI layout-evidence case is skipped. The direct UI height and private budget
regressions both execute and pass in that suite. Diagnostics05 subsequently passes 1,815 UI
tests with the same single manual skip. Both complete facade/probe profiles06/07 pass 109 tests,
each with nine manual skips. Strict08 fails two type-complexity errors in the new metrics-event
return types; diagnostics Clippy09, frozen diagnostics enum check10 and format11 pass. Required
hardware12 passes four existing Apple M4/Metal offscreen cases, with 114 other cases unselected.
These are v7 results, before the later scale correction, and not a new native mouse GPU oracle.

A later bounded source audit identifies NP-SCALE-ROUNDTRIP-001 (P2): the adapter observes scale
only at pointer/wheel callbacks. Down at scale one, accepted scale two then one, and Up at
scale one without intervening pointer input can retain click qualification in both ordinary
and pending-rebind paths. Completed multi-click history can survive the same excursion. After
the v7 chain terminates with exact input custody, tests-only v8 executes run38: both tests fail.
Its queue fixture completes both ordinary and pending-rebind variants before asserting; both
record held Right Up.is_click=true and subsequent Left Down.click_count=2, instead of false
and one. The concrete native activation is four instead of three. Those variants are two
observations in one test, not two additional reported tests. The other reported test is the
strengthened existing cancellation/activation journey. Original reports and REDs remain intact.

The v9 correction reuses the existing exact-f64 scale invalidation at each accepted native
transition: ordinary metrics must first pass renderer acceptance, while pending metrics must
first pass portable geometry validation at arrival. Acknowledgement is too late to retain an
intermediate excursion. Held buttons remain present, while click qualification and completed
sequences are invalidated. Duplicate and rejected metrics do not enter these success branches.
A private tuple alias removes strict08's type complexity without changing the packet. No new
queue, public context, state reset or renderer-coalescing rule is introduced. The v8 test source
is unchanged in v9. Complete native39 passes 178 tests; consumers40/41 pass 109 each, format43,
GPU44 and frozen diagnostics45 pass. Strict42 then finds duplicate loading of the existing unit
support module. V10 loads that same cfg(test) module once at the crate root and both unit suites
import it; production logic and every assertion remain unchanged. Final native47 passes all
178 tests with zero skips. Both final consumers48/49 pass 109 each, with nine manual skips.
Strict all-target46, format51 and frozen diagnostics52 pass. Required hardware50 passes the
same four existing M4/Metal offscreen cases; it does not execute the new native mouse sequence.

Run21, before the footer addition, passes 30 adapter/owner tests on the v4 input. Its stronger
returning-drag journey first focuses the sibling text field and requires IME Enable. A non-click
button release emits no IME request and preserves zero extra activation; the next genuine click
activates and requires Disable. A separate real native-event pair case observes actual UI
dispatch counts: B's unmatched release cannot consume A's held Down, closing A rejects its stale
callback, and B retains a fresh two-event click. These assertions establish injected Window
isolation and focus behavior, not independent physical devices or OS capture. No general pair
bootstrap or raw Application inspection surface is introduced.

The early own-base surface13 gate passes before the direct UI height test is added. Final
own-base28 fails one category: that new fixture adds one literal UiTree type use, raising the UI
text count 2,139->2,140. Workstream29 still fails the same 14 growth categories as before, now
including this extra UI occurrence (2,112->2,140 against the original baseline). The scanner,
rules and baseline remain unchanged; no complete repository-policy acceptance is claimed.
Retained-debt30, ADR31, workstream32, skills33, teaching34 and whitespace35 pass. Final layering36
and topology37 also pass. Sealed own-base53 and workstream54 retain exactly those one/14
failures. Retained-debt55, ADR56, workstream57, skills58, teaching59 and whitespace60 pass on
final documents. The receipts are retained alongside the
[raw evidence archive](evidence/u26-native-pointer-2026-11-01/README.md).

The frozen v7, v8 and v9 manifests each name 799 local source/build inputs and 20 changed
Rust/contract paths. V8 changes only the two test files from v7; v9 changes the three native
production files and ADR 0263 from v8. Core/UI/Runtime production and tests remain exact v7
inputs, keeping their completed owner suites separate from the corrective native execution.
V10 retains the same 799 named inputs and adds window_install.rs to the changed snapshots,
for 21 Rust/contract paths. Its only delta from v9 is three test-module/import paths. All 799
inputs and 21 changed snapshots match after final46-52. Source/build custody is distinct from
final document snapshots and review scope. Cargo checks
run serially on Rust 1.92 with locked/offline dependencies, the shared target, one build job,
disabled incremental compilation and two test threads (one for GPU). Only fret-ui test/dev debug
symbols are omitted for storage. Default in command labels means diagnostics disabled; the
commands explicitly use --no-default-features. This is neither a release timing tuple nor exhaustive external
input, binary, allocator/copy/live-set or performance attestation.

Bounded source reviews cover their exact successive inputs: initial metrics ordering, v3 mouse/
blur/click corrections, v6 input-prefix geometry and v7 height-shortcut delta. They find no
confirmed P0-P2 in those scopes and run no parent tests. Runtime23/24/26 remain actual failed
input-layout evidence despite the limited v6 source judgment. The v7 review verifies why the
manual width contract was inapplicable and why existing solved or widget fallback is used;
it did not independently reproduce the diagnostic or attest the then-pending UI test. The later
independent v9 closure closes NP-SCALE-ROUNDTRIP-001 at source level in both success paths and
finds no new confirmed P0-P2 in that delta. Its v10 test-plumbing exclusion remains explicit.
The separate v10 supplement checks the shared support/import delta, unchanged registered test
code and v9 production hashes, finding no confirmed P0-P2 in that source-only scope. Neither
closure report claims actual Clippy, test or GPU execution.
Original reports and hashes remain unchanged, with parent execution tracked separately.

The native callback exercises use opaque targets, injected renderers and actual winit event
values. Pressed/capture cancellation is directly checked by the parameterized UI fixture; the
native activation case does not independently inspect hover state. New native OS capture,
touch/pen/unknown-source support, physical keyboard/mouse/IME callback timing, OS candidate UI,
surface presentation, frozen release/memory measurements and U26-U29 completion remain open.
The sanitized console preflight at 2026-11-01T00:16:10Z reports locked and is not an OS-input result.
