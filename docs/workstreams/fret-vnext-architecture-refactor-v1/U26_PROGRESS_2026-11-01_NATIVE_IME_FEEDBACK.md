# U26: present-bound native IME feedback

Date: 2026-11-01. Base: `1a9a88748bc414c3ad45c3860fdc0da2cc4782ba`.
Status: bounded implementation, functional verification and source closure complete;
legacy-surface policy remains FAIL. The [raw receipt](evidence/u26-native-ime-feedback-2026-11-01/README.md)
retains the original failures, review inputs and execution limits.
No U26-U29 or actual OS text-client/IME/candidate/presentation completion is claimed.

The [native ingress slice](U26_PROGRESS_2026-11-01_NATIVE_TEXT_INGRESS.md) connects winit values
to the exact lifecycle queue but leaves native IME enablement/caret feedback absent. This slice
uses the UI owner's current paint phase to capture an opaque focus identity and logical caret
area, returned with the complete scene directory. It carries no committed/preedit text or code.
Exact scope, code epoch, element/kind and lowering provenance define stable focus equality;
without stable provenance, equality is publication-local. Author test IDs are not session keys.

The feedback accompanies the render/present ticket. Only successful present stores it on the
native target. Input, new rendering or retirement invalidates that target's previous feedback;
renderer coordinates, metrics and the lifecycle's exact current publication must still match at
consumption. A pending input queue waits for another frame. An explicit non-text painted focus
means disable; absence of a new usable frame does not silently become a fresh enable request.

The real Window owner calls the native request adapter on its thread after Application/target
borrows end, combining Open generation with actual Window focus. Only cursor-area capability
is advertised through the pinned `request_ime_update` API. Coordinates remain logical and are
converted once by winit. No surrounding text, hint/purpose or range-query/replace callback
support is inferred from this connection. Same-target publication preserves a session; caret/
metrics changes update it and actual focus changes disable then enable. Blur, close, shutdown
and recovery disable an applied session. Renderer-only rebind preserves the same logical
Window's applied session and waits for acknowledgement plus a fresh successful presentation
before applying new feedback. Request errors stay observable and do not imply a Runtime fault.

The first focused run01 passes all ten private request-protocol tests and fails the new concrete
lifecycle/core journey's required Update after an edit. Diagnostic04 keeps that failure and shows
an empty request list. NullRenderServices returns zero glyph advance: text insertion does not
move its caret, so request deduplication is correct. The test-only correction gives the field a
four-DIP top margin after the edit, requiring both an actual geometry change and exactly Update
without a session restart. No production behavior or request tolerance is changed. A second
owner case requires no enable on failed render, pending rebind or acknowledgement alone; only
its first successful present can enable. Focused05 passes the corrected geometry journey and
all ten protocol tests but fails the rebind case: it injects a click before the first actual
layout, so no field acquired focus. The second test-only correction performs the first failed
render's layout/paint before pointer injection, then retains that input while rebind is pending.
No production admission or request rule changes. Focused06 passes all 12 tests (1,227 unselected).

The later parent architecture audit identifies a gap in the initial feedback draft: it disables
an applied OS session while the renderer rebinds. ADR 0338 distinguishes renderer binding loss
from replacement of the logical Window. ADR 0012 is prospectively revised to preserve an
already applied same-Window session and suspend new feedback; blur/close/recovery still disable.
The initial rebind test has no applied session and cannot establish that continuity. Run20 adds
an active-focus/preedit regression and genuinely fails with the recorded request `[Disable]`.
The minimal production correction moves only renderer rebind from the explicit disable branch
to WAIT. Run21 passes all 13 focused cases, including the new continuity case: no requests while
pending or on acknowledgement alone, no restart after same-target fresh presentation, Update
after the subsequent committed edit changes geometry, and Disable on close. The test backend's
existing render mode becomes a shared Cell so the fault can occur after successful frames.

The core journeys inject initial pointer focus, native focus values and a renderer; recording
request sinks prove contents/order only, not OS candidate placement or live callbacks. Independent
bounded source review finds no confirmed P0-P2, without claiming compile/test or OS success.
The exact reviewed source hashes remain separate from parent execution and fixture corrections.
That first report reviews the initial draft and does not retroactively attest the later
session-continuity revision. The narrow rebind follow-up also finds no confirmed P0-P2 and
checks the exact final-v2 hashes without running tests or reading validation21. Parent logs
supply the executed results separately. The active-preedit regression delivers Enabled and
Preedit through the queue but does not independently inspect a marked UI snapshot. Its equal
geometry means the ack-only empty-request assertion also depends on deduplication; inspected
feedback invalidation/getter/present gates supply that part of the source evidence. No new
regression separately exercises shutdown/recovery or blur/close during pending rebind.
Neither source review nor passing injected-core tests establish desktop input-method behavior.

The extra own-base legacy delta02 fails one category: a single new internal UiTree type use
raises fret-ui's textual host.ui-tree-generic count from 2,138 to 2,139. No ordinary public context
is added, but the gate remains FAIL. The scanner/baseline/rule are not changed or suppressed.
Retained-state debt03 passes. Own-base delta19 confirms that same +1 failure before final
documentation. Final own-base37 fails in two categories: the same UI count plus a new type
mention in the alignment documentation (docs 82 to 83). Workstream
baseline18 fails in the same 14 growth categories already present at this slice's base, with
this slice's additional type use inside the existing UI category (2,112 to 2,139 against the old
baseline); final38 confirms those 14 categories. Full repository-policy acceptance is not claimed.

ADR 0012 records the owner/ticket/session boundaries. The serial 07-13 checkpoint completes
before the rebind revision: 3,044 default tests (1,805 UI, 1,095 Runtime, 144 native host), 1,814
diagnostics UI tests, 106 facade/heap-probe tests, both strict lint profiles, format and four
required M4/Metal tests pass. The manual UI layout-evidence case and nine manual consumer cases
are skipped in their ordinary suites. All 791 named local inputs match that checkpoint; it is
not final host acceptance after the revision.

Only the native branch, test support and ADR change afterward; UI/Runtime production and test
inputs remain exact. The final serial chain supplies the revised host/consumer acceptance:

| Check | Outcome |
| --- | --- |
| UI/Runtime07, unchanged by the rebind revision | 1,805 UI and 1,095 Runtime PASS; one manual UI case skipped |
| Diagnostics UI08, unchanged | 1,814 PASS; one manual UI case skipped |
| Final native host22 | 145 PASS, zero skips |
| Final facade/heap probe23 | 106 PASS; nine manual cases skipped in this suite |
| Final strict owner/consumer Clippy24 and affected format25 | PASS |
| Final required native-manifest hardware26 | Four PASS on Apple M4/Metal; offscreen submission/completion/readback |
| ADR31, workstream32, skills33, retained debt35, layering39, topology40, teaching41 | PASS |
| Own-base37 / workstream baseline38 | FAIL: two / 14 growth categories; no rule, scanner or baseline waiver |

The first final-policy invocation mistakenly selects system Python 3.9. Runs27-30 cannot import
stdlib tomllib and teaching34 cannot use zip(strict=True); those are interpreter failures, not
executed gate verdicts. Runs37-41 repeat only the affected checks with the existing Python 3.14.
Original argv, streams and failures remain retained; no script implementation is changed.

`final-local-inputs-v2.json` names 791 local source/build inputs and 14 changed Rust/contract
snapshots. Its v1-to-v2 delta records the narrow native rebind branch, shared mock render mode,
owner regression and prospective ADR revision. All 791 named inputs and all 14 snapshots match
after final execution. Final document snapshots and the parent source/execution ledger are
retained separately. This is scoped local custody, not exhaustive external-input, final test-binary
or performance attestation. Cargo checks use Rust 1.92, locked/offline dependencies, the shared
target, one build job, two test threads (one for GPU), and disabled incremental compilation.
The low-storage tuple omits only fret-ui test/dev debug symbols. The new focus metadata, paint
capture, borrowed validation, cloning and ticket/target storage remain total frame cost, not a
measured improvement or frozen release baseline.

Native callback timing across Redraw, spontaneous OS IME transitions, an identified full text
client, real keyboard/pointer/candidate/focus/DPI journeys, OS-surface presentation, complete
workload and release/copy/allocation/live-set campaigns, packaged cold authors, inherited legacy
surface debt and the U29 decision remain open. This connection does not implement the native
typing CLI scenario or admit a new cost comparison. A sanitized console preflight reports locked;
that observation is not a surface/IME outcome.
