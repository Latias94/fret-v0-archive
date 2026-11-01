# U26: exact typing field pixels through independent scene references

Date: 2026-11-01. Base: `00aded69df0748f948897d0a9471f15da6ea413c`.
Status: exact-pixel/negative-control, affected functional acceptance and bounded source review PASS.
Own-base surface policy passes; inherited workstream surface policy remains FAIL. No U26-U29, native OS or cost admission is claimed.

The prior receipt proves independent retained text/UTF-16 state and mirror pixels, while its
multi-row marked-color predicate cannot identify exact glyphs or caret/selection pixels. This
slice strengthens the same required-hardware two-cycle test. The Workbench, eight input requests,
expectations, font assets/profile, report schema, native lifecycle and frame driver are unchanged.
No production owner, public authoring API, scheduler or runtime observer changes.

## Exact reference boundary

A separate renderer prepares literal base/preedit strings with the fixed eight-face font tuple.
Its ordinary caret and line-metric service supplies expected glyph advances and line geometry.
The test constructs reference SceneOp text/quads directly, without a TextInput, UI layout, input
listener, Workbench observation or script oracle. Eight reference images express the fixed states:
typed a😀z, reversed z selection, 文 composition, committed a😀文, 候 composition, cancellation,
ordinary !, and empty clear. Default field palette, 8/6-DIP padding and 40-DIP height are frozen
before execution. Both actual/reference images use 320x280 and field origin(0,80), preserving
fractional geometry and rasterization phase. The native CLI measurement tuple is not altered.

Every pixel in the interior text viewport x8..312/y86..114 must match the corresponding literal
image. This includes glyph contours, marked background, underline, selection, caret and their
absence at the other steps. The existing literal mirror Window, committed model/edit checks,
fixed chrome/rows and explicit close/retirement remain. Actual RenderFrame sequence is retained
through backend preparation and completed readback; request N requires sequence N+4. The two
setup frames and two initial-Window frames stay explicitly outside those input requests.

Three extra reference images deliberately change only one feature: caret x+1, selection width+3,
or 文->候 at the same base/insertion point with equal 13-DIP advance. The same exact comparison
must reject them. Actual05 observes 32/66/162 differing pixels respectively, repeated in cycle two,
while all 16 positive frames match. Those six negative observations belong to one registered test,
not six additional test cases. Reference resources are retained until GPU completion/readback,
the manifest is dropped, every prepare is released, and live text blobs must return to zero.
There are 11 independent reference GPU submissions/readbacks (eight correct, three controls),
in addition to the 19 Workbench and two mirror-Window lifecycle presentations. Reference frames
are renderer evidence, not extra native lifecycle presentations or input-latency samples.

The reference shares renderer, font, metric and readback interfaces; its hand-authored placement
formula encodes the same intended single-line policy. A common erroneous metric, placement or
rasterization can agree on both sides. This independently tests the fixed UI composition against
ordinary primitives; it is not an external raster golden or a proof of all typography errors. The captured CPU owner/UTF-16 evidence remains the prior receipt's exact-source
result. No actual OS text-client callback or candidate-window placement is inferred.

## Original source and execution checkpoints

A test-only lifecycle-port observer was explored in source, but the native frame driver is
concrete to NativeLifecyclePort. Adopting that decorator would change the driven scheduler path.
Its exact uncompiled source and worker report remain archived as unadopted; only that newly
owned untracked file was removed. Actual pixels avoid a new observer or API.

Initialv1 uses passive UI rectangles/text in eight static reference rows. Compile01 stops before
execution because its iterator borrows View under use<>. V2 holds the vector and preserves the
render contract. Hardware02 actually fails four caret-corner pixels at request 1; all compared
text pixels match. A temporary frame 2/5 SceneOp diagnostic03 retains the same failure and shows
why: reference layout rounds the caret to (39,252,1,16), while actual is (38.665527,92.11621,1,
15.767578). The supplied literal font metrics already held the correct fractions. This is a
non-equivalent reference-geometry issue, not a demonstrated product caret defect. No tolerance
or ignored pixels are introduced. Diagnostic source/logs remain separate and the temporary code
is precisely removed before the next candidate.

V4 replaces only the reference implementation with direct SceneOps at the actual coordinates;
no passive-layout quantization occurs. Existing GPU submission/readback is extracted unchanged
into a shared local helper. Hardware04 passes the complete two-cycle test with every interior
pixel exact. V5 adds three isolated negative controls and the reference live-blob zero assertion.
Hardware05 passes all positive/negative observations and exact 19 Workbench/two oracle frames,
isolated close, target/renderer release acknowledgements and consuming final exit. Original01-03
retain their failures and scope; they are not rewritten as passing product evidence.

## Affected acceptance

All 820 named local source/build/asset inputs and both changed snapshots match after final05-12.
Only two test files differ from the base; product owners, script, font tuple, lock and UI state
tests remain exact. The prior complete UI-state results retain their exact-source scope and
are not relabeled as new executions. Independent source review is separate from parent execution.

| Executed check | Result |
| --- | --- |
| Focused exact field/negative05 | One PASS, 33 cases unselected; 16 positive requests and six control observations |
| Required hardware06 | Seven PASS on Apple M4/Metal: two fonts and five manifest cases; 27 unselected |
| Complete facade/heap07 and unprofiled08 | 109 PASS each; 11 manual cases skipped each |
| Strict all-target owner/font/consumer09 and format10 | PASS |
| Layering11 and topology12 | PASS |
| Own-base surface13 | PASS against this slice's base |
| Workstream surface14 | FAIL in 14 inherited categories; scanner/rules/baseline unchanged |
| Debt15,ADR16,workstream17,skills18,teaching19,whitespace20 | PASS |
| Sealed own-base21 / workstream22 | PASS / unchanged 14-category FAIL |
| Sealed debt23,ADR24,workstream25,skills26,teaching27,whitespace28 | PASS |

The independent v5 Codex source review finds no confirmed P0-P2 within the two-file delta and
necessary supporting contracts. It preserves v4/v5 hashes, inspects 17 of the 820 named entries
plus five supporting modules checked against base, and reads no parent execution results. Parent
execution separately checks all 820 current inputs. The reviewer confirms the prepare/release
counting, post-completion disposal, shared readback order, actual frame identity and the same
predicate for controls. Its common-mode boundary remains explicit; no broader test expansion or
runtime claim follows. All agents are closed.

Cargo uses Rust 1.92, locked/offline, one build job, shared target and disabled incremental
compilation. Test concurrency is two, hardware one. Only fret-ui test/dev debug symbols are
omitted. This is not exhaustive external/build/binary, allocation/copy/live-set or performance
attestation. Native OS input/candidate/surface, physical scanout, full workload/scales, release
costs, packaged cold authors and U26-U29 remain open.

The [raw evidence receipt](evidence/u26-typing-geometry-2026-11-01/README.md) retains original
source/proposals, failed01-03, passing04-12, independent review and sealed policy/document checks.
