# U26: native keyboard, focus and IME ingress

Date: 2026-11-01. Base: `ae00fb2d881d5f5e64d32bcda76b372e51bb7d2b`.
Status: bounded implementation, functional verification and source closure complete.
The workstream legacy-surface gate remains FAIL. The
[raw receipt](evidence/u26-native-text-ingress-2026-11-01/README.md) preserves original failures,
reviews and verification limits.
No U26-U29 or native OS text-client/IME/presentation completion is claimed.

## Native ownership and transport

The earlier [controlled receiver receipt](U26_PROGRESS_2026-11-01_CONTROLLED_TEXT_RECEIVER.md)
proves portable input and required M4/Metal offscreen correctness. At that checkpoint the concrete
native lifecycle translated only metrics. This slice connects admitted winit keyboard, modifier,
Window focus and IME values to the existing exact-Window lifecycle input queue. It adds no second
UI runtime, public authoring context, callback product, dependency or prelude.

The private per-member adapter stores raw modifiers, AltGr and composition activity. Real key
presses emit physical KeyDown before filtered committed text, preserving repeat and Unicode.
Synthetic focus presses reconcile AltGr without replaying shortcuts/text; synthetic releases may
release held keys. Blur clears adapter state and forwards Window focus. Preedit and
DeleteSurrounding keep their UTF-8 byte coordinates; empty-preedit before commit is preserved.
The UI continues to own editing, command suppression and cross-channel deduplication.

Translation invokes no author handler. Exact native generation, accepted/nonclosing membership
and ordinary recovery admission are checked before enqueue. During renderer rebind, owned events
stay in the same queue and frames wait for exact target acknowledgement. This is the parent's
explicit extension of the worker's original non-rebind caller assumption. Metrics retain their
existing coalesced path. Normal close drops the Window's queued data without executing it or
allocating a temporary collection. Native post-frame IME enable/caret feedback is still absent.

## Input turns and bounded continuation

`ApplicationLifecycle::begin_input_turn` owns the next monotonic TickId and checks ordinary
admission. The native frame calls it once before each input drain, including an empty batch,
not once per event or runtime fixed-point iteration. Closed admission does not advance it;
exhaustion requests recovery rather than saturating/reusing an identity. The host receives no
Application borrow or arbitrary clock-assignment capability.

The default 64-event scheduling cut uses borrowed lookahead to finish at most two extra queued
events for an adjacent KeyDown/TextInput packet or matching IME/text echo. Starting a two-event
packet requires capacity for both. Unrelated tail work stays in the next turn. The frame reports
pending input only for its own Window, and concrete completion supplies that Window through the
existing redraw-request vector; POLL alone is insufficient. No extra queue or token authority is
introduced. ADR 0012 records these boundaries.

This is a rule for already queued adjacent events. Matching bytes are not proof of OS input
identity. An echo delivered after a completed Redraw is outside this helper and still requires
real platform callback/turn evidence. It is not silently classified, awaited or suppressed by a
new cross-frame heuristic.

## Executed failures, corrections and review

Original command streams, results, source snapshots and reports remain distinct:

- Run01 passes nine adapter tests and two concrete lifecycle/core/controlled-View regressions:
  11 PASS, 120 unselected. Those original assertions do not catch a permanently frozen tick.
- Run02 executes a genuine RED: after an accepted `界` commit/echo, later real text `界` is lost.
  History stays at `a🙂界界` rather than `a🙂界界界` because the new lifecycle never advanced TickId.
  The deduper and expected text are not weakened.
- Run03 stops before execution: a new FakePort test calls frame-port-only `recovery_requested`.
  The fixture is corrected to inspect the same Application's actual restart reason.
- Run08 passes the fresh-input and rebind cases, then genuinely fails backlog/echo handling:
  redraw requests are empty and history is `[界, 界界, 界界!]` instead of one redraw plus `[界, 界!]`.
- Run09 passes all 12 native adapter/concrete-owner tests, including four budget/order variants.
  Its two runtime clock tests fail only the newly authored final-exit expectation after their
  clock/admission assertions: existing restart must not become clean Exited. The corrected
  fixtures require ExitedWithFailure, the exact original RuntimeRecovery reason and zero unknown
  leaked targets. Run13 subsequently passes both corrected tests (777 other tests unselected).
- Checkpoint04 then passes all 1,227 runtime/host tests with zero skips: 1,095 runtime and 132 host.
  Checkpoint05 passes 106 facade/heap-probe tests with nine manual cases skipped. Strict06 and
  format07 pass; Hardware14 executes all four native-manifest cases on actual M4/Metal. These
  checks precede the last capacity correction and are not final host-source acceptance.
- Independent source review closes the clock and redraw findings, but its first follow-up finds
  R1: after TextInput/Commit consumes one extension slot, the helper can start another same-text
  KeyDown with one slot left and split its TextInput. No deletion, reordering or lost fresh text
  is asserted. The original four variants have an unrelated `!` tail and miss this overlap.
- Run15 genuinely fails a fifth, same-text real-repeat variant using actual UI dispatch counts:
  the first batch dispatches 66 events instead of 65. The correction requires two remaining slots
  before entering Commit/KeyDown/TextInput. The five variants retain exact text, same-Window
  continuation and no-extra-continuation assertions. Final revalidation passes in runs16-20;
  the narrow R1 source closure finds no direct new P0-P2. That report does not assess run16
  terminal results; the parent logs and final source check supply execution separately. The
  original reports are not rewritten.

The concrete native tests submit actual winit event values through the real core/application,
with an injected renderer and an explicitly injected initial pointer click. They prove enqueue
ordering and later receiver entry, not live OS callbacks, native pointer translation, candidate
UI or activation. The budget test is one test containing five variants, not five reported tests.
Its counters are actual UI phase observations, not event counts inferred by a source scanner.

## Validation tuple, policy and source custody

Cargo checks are serial, use Rust 1.92, locked/offline dependencies and the shared target, and
explicitly disable incremental compilation. The low-storage tuple omits only fret-ui test/dev
debug symbols. It is not a release timing tuple. Input-clock, queue and scheduling work still
belongs to total frame cost; earlier receipts are not same-source performance controls.

| Check | Outcome |
| --- | --- |
| Runtime04, unchanged by the capacity correction | 1,095 PASS |
| Final native host16 | 132 PASS, zero skips; final packet-capacity branch and five variants |
| Final facade/heap probe17 | 106 PASS; nine manual cases skipped in this suite |
| Strict18 and format19 | PASS |
| Required M4/Metal hardware20 | Four PASS; 25 tests unselected by the filter |
| Native source delta10 vs `ae00fb2d88` | PASS; no counted legacy-surface growth |
| Workstream baseline11 vs `7c9c5362d2e275badd59a57f64657204a60c0638` | FAIL in 14 preexisting categories; no scanner/rule/baseline waiver |
| Retained-state debt12 | PASS |
| Final own-base delta21, layering22, topology23, ADR24, workstream25, skills26, teaching27, whitespace28 | PASS |

`final-local-inputs-v3.json` names 788 local source/build inputs and eight changed Rust/contract
snapshots. The v2-to-v3 delta is only the two-slot capacity guard and stronger budget fixture;
Runtime source is unchanged. All 788 named inputs and all eight snapshots match after final
execution. Final document snapshots and the parent review-closure ledger are retained separately.
This is scoped local custody, not exhaustive external inputs, complete agent-command recording,
final binary identity or performance attestation.

Native enable/caret feedback, an identified OS text-client callback consumer, real keyboard/
pointer/candidate/focus/DPI/composition journeys, OS-surface presentation, frozen release costs,
complete allocation/copy/live-set, packaged cold authors, the inherited policy failure and the
U29 disposition remain open.
