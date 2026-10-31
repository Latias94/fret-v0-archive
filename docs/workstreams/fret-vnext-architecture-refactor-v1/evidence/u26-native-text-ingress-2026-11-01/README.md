# Native keyboard, focus and IME ingress — 2026-11-01

Base: `ae00fb2d881d5f5e64d32bcda76b372e51bb7d2b`.
Outcome: **bounded functional and source closure PASS; inherited workstream surface policy FAIL**.
No U26-U29 or real OS text-client/IME/presentation completion is claimed.

Archive: `raw-validation.zip`, 270 entries, 1,839,520 bytes; SHA-256
`b37ab087c4919586e17208ea7d28aebe79935c72ef89e6b6dcfc6e9fe9bb39aa`.
ZIP CRC and every content entry's byte length/SHA-256 match the embedded archive manifest.
The [progress receipt](../../U26_PROGRESS_2026-11-01_NATIVE_TEXT_INGRESS.md) describes the
owner boundary, exact corrections and remaining native/cost obligations.

A private per-native-member adapter maps physical keys, modifiers, Window focus and all five
pinned winit IME variants into the existing exact-Window input queue. It filters control text,
preserves Unicode/repeat and UTF-8 IME offsets, keeps AltGr distinct and prevents synthetic
focus presses from replaying shortcuts/text. Author handlers run later during ordinary frame
drain. Rebind keeps queued data for the same target; close discards it without executing it.
No callback owner, UI runtime, public authoring context, prelude or dependency is added.

Runtime owns monotonically increasing input turns, checked before each native drain. Closed
admission does not advance the clock; exhaustion requests recovery. The 64-event scheduling
cut may finish at most two extra already-queued events for an adjacent key/text packet or
matching IME echo. It cannot start a two-event packet without capacity for both. Remaining input
requests the same Window's redraw through the existing native handoff. The rule neither waits
for future callbacks nor establishes OS input identity across a completed Redraw.

| Executed final check | Outcome |
| --- | --- |
| Complete Runtime04, unchanged by the final host correction | 1,095 PASS |
| Complete final native host16 | 132 PASS, zero skips; contains nine adapter tests and three concrete native regressions |
| Final facade/heap-profile probe17 | 106 PASS; nine manual cases skipped in that suite |
| Strict all-target owner/consumer Clippy18 | PASS |
| Affected-package format19 | PASS |
| Required native-manifest hardware20 | Four PASS on Apple M4/Metal; 25 tests unselected by the explicit filter |
| Final own-base surface delta21 | PASS; no counted growth against this slice's base |
| Layering22, topology23, ADR24, workstream25, skills26, teaching27, whitespace28 | PASS |
| Retained-state debt12 | PASS |
| Workstream baseline11 | FAIL in 14 preexisting categories; no scanner, rule, baseline or waiver changes |

The complete pre-capacity checkpoint04 executes 1,227 tests with zero skips: 1,095 Runtime plus
132 host. Only host capacity/test bytes change afterward; Runtime source stays exact. Final16
revalidates all 132 host cases rather than relabeling the earlier host checkpoint. Consumer,
lint, format and required hardware also rerun on that final host source. All 28 recorded command
results, argv, streams and source/review snapshots remain available, including failed results.

Original run02 is genuine RED: a later matching ordinary TextInput is lost because the native
Application clock never advanced. Original08 genuinely records an empty redraw list and extra
`界` insertion when the budget splits a commit/echo. Original15 genuinely records 66 first-batch
dispatches instead of the required 65 when a fresh same-text repeat packet is partially consumed.
Their expectations are preserved. The final single budget test executes five prefix/order/tail
variants with actual UI dispatch counts, exact values and continuation assertions; it is not
five separately reported tests.

Original03 is a new fixture compile failure, and original09 passes 12 native tests while two
runtime fixtures fail an incorrect clean-Exited teardown assumption after restart. Those tests
now require ExitedWithFailure, the original RuntimeRecovery reason and zero unknown targets.
Run13 and full Runtime04 pass the corrected tests. Production recovery is not relaxed, and
neither failed run is rewritten as PASS.

Independent bounded source review closes the clock/redraw findings. Its first follow-up keeps
F3 partially open because of R1. The later exact two-slot guard is independently source-closed
with no direct new P0-P2. That last reviewer does not read final16 terminal results; parent logs
and source custody supply execution separately. Original runtime-pending review wording and
all read/hash manifests remain unchanged. The parent closure ledger records this distinction.

`final-local-inputs-v3.json` and `final-executed-source-custody.json` match all 788 named local
source/build inputs and all eight changed Rust/ADR snapshots after final execution. Six final
document snapshots are separate. The v2-to-v3 source delta is only the two-slot host guard and
stronger budget fixture; the earlier private final-exit fixture correction is separately recorded.
This is scoped local custody, not exhaustive external-input or final test-binary/performance
attestation, and not a claim to have recorded every agent tool command.

Cargo checks are serial with Rust 1.92, locked/offline dependencies, the shared target and
incremental compilation disabled. The low-storage tuple omits only fret-ui test/dev debug
symbols. It is not an admitted release timing tuple; clock/queue/scheduling work remains part
of total cost. Earlier measurement receipts are not same-source performance controls.

The concrete core tests inject actual winit event values, an initial pointer click and an injected
renderer. Hardware tests execute GPU submission/completion/readback on offscreen targets.
These prove neither live OS callback/turn timing nor native pointer acquisition, IME activation,
caret/candidate UI, an attached OS range-query/replacement client, or surface presentation.
Native feedback and interactive journeys, complete workload/cost/allocation/copy/live-set
campaigns, packaged cold authors, inherited surface policy and the U29 decision remain open.
