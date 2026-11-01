# Exact typing field pixels - 2026-11-01

Base: `00aded69df0748f948897d0a9471f15da6ea413c`.
Outcome: **exact-pixel/negative-control, affected functional validation and bounded source review PASS;
own-base surface PASS; inherited workstream surface FAIL**. No U26-U29, native OS/surface,
external font-golden or cost admission is claimed. The
[progress note](../../U26_PROGRESS_2026-11-01_TYPING_GEOMETRY.md) records the contracts and history.

Archive: `raw-validation.zip`, 183 entries, 773,767 bytes; SHA-256
`405dfcbefc395da5d8efce200ff1f3a016296412db007773d0215323fa07041b`. ZIP CRC and every content entry's byte length/SHA-256 match the embedded
manifest. All 28 original command outcomes retain argv, controlled environment and streams,
including every failure. [Archive metadata](archive-info.json) records identity and scope.
The pre-identity receipt body is archived separately to avoid self-reference; packaging-only
checks are retained in `post-package-validation/` beside the ZIP.

The existing two-cycle typing test now compares every pixel in the interior text viewport with
independent literal SceneOp references at the same coordinates. Eight positive states explicitly
compose base/preedit glyphs, selected range, marked background/underline and caret. Expected data
comes from literal text/states and separately prepared real-font metrics; it never reads actual
field geometry, signals, script expectations or pixels. The actual Workbench still uses the
same native lifecycle/frame driver, font tuple, eight input requests and report schema.

Three deliberately wrong reference images isolate 文->候 at the same insertion/advance, caret
x+1 and selection width+3. The same exact comparison rejects them:32/66/162 differing pixels,
repeated in cycle two. Sixteen requests and six control observations are inside one existing
registered test, not additional reported tests. Exact renderer frame sequence N+4 ties each input
to its completed readback. Reference prepares remain owned through GPU completion; after dropping
the manifest, each prepare is released and live text blobs must return to zero.

Eleven independent reference submissions/readbacks (eight positive, three controls) are separate
from 19 Workbench/two mirror-Window lifecycle presentations. They are renderer evidence, not
native lifecycle presentations, asynchronous request accounting or timing samples. Existing
literal mirrors, fixed chrome/rows, close/final-exit and release/renderer/target checks remain.

| Executed final check | Outcome |
| --- | --- |
| Focused05 exact fields/negative controls | One PASS; 33 unselected |
| Required hardware06 | Seven PASS on Apple M4/Metal, 27 unselected: two fonts,five manifest cases |
| Complete facade/heap07 and unprofiled08 | 109 PASS each, 11 manual cases skipped each |
| Strict all-target owner/font/consumer09 and format10 | PASS |
| Layering11 and topology12 | PASS |
| Own-base surface13 | PASS |
| Workstream baseline14 | FAIL in 14 inherited growth categories; no rule/scanner/baseline waiver |
| Debt15,ADR16,workstream17,skills18,teaching19,whitespace20 | PASS |
| Sealed own-base21 / workstream22 | PASS / unchanged 14-category FAIL |
| Sealed debt23,ADR24,workstream25,skills26,teaching27,whitespace28 | PASS |

Initial01 is a fixture lifetime compile error under use<>; no tests execute. V2 owns its vector.
Hardware02 genuinely fails four first-step caret-edge pixels. Temporary diagnostic03 retains
that failure and shows the passive UI reference rounded fractional caret geometry through its
layout engine. Reference rect(39,252,1,16) differs from actual(38.665527,92.11621,1,15.767578).
This is a reference mismatch, not a demonstrated product caret defect. The original font metrics
already contain correct fractions; no tolerance or ignored pixels are introduced. The exact
temporary source is retained and precisely removed after terminal execution.

V4 replaces the passive UI reference with direct literal SceneOps at actual coordinates and
restores 320x280. Hardware04 passes every interior pixel across both cycles. V5 adds isolated
controls and reference live-resource zero; focused05 and complete06 pass. The extracted shared
GPU submit/readback helper preserves actual queue/map/poll/validation ordering.

A test-only port observer was explored but remains unadopted: the native frame driver is concrete
to NativeLifecyclePort, and a decorator would change the driven path. Its source/worker report
are archived without compilation or execution. Only its exact newly owned untracked file was
removed. No product API, scheduler, runtime observer or production measurement changes.

All 820 named local source/build/asset inputs and two changed snapshots match final05-12. Only
two test files differ; UI/Runtime/native owners, lock, workload/script/fonts and CPU state test
sources remain exact base. Earlier complete UI-state suites retain their original exact-source
scope; they are not counted as new executions. Document snapshots are separate. Named custody
is not exhaustive external/build/binary, allocation/copy/live-set or performance attestation.

The independent v5 Codex source review finds no confirmed P0-P2 in the two-file delta and
necessary supporting contracts. It checks only 17/820 named entries plus five support modules
against base and reads no parent execution results. It preserves v4/v5 hashes and confirms
per-prepare release after GPU completion, shared readback order, actual frame IDs and negative
predicate reuse. Parent custody independently checks all 820 current inputs. No reviewer runtime
or whole-manifest verification is claimed; all agents are closed.

The reference shares renderer/shaper/fonts, metric interfaces, readback helper and the intended
single-line placement policy. A shared erroneous advance/baseline/placement can agree on both
sides. This is differential evidence
for fixed UI composition and actual visual geometry, not an external raster golden or coverage
of arbitrary scripts/scales/fonts/transforms/platforms. The fixture is 320x280, scale 1. No native OS
input-method/candidate/surface or physical scanout trial is inferred. Full workload/scales,
release/copy/memory, packaged cold authors and the U29 disposition remain open.

Cargo runs serially on Rust 1.92 locked/offline, one build job, shared target, disabled incremental
compilation, two test threads (hardware one), only fret-ui test/dev debug symbols omitted. Test
reference rendering and negative controls are excluded from all performance claims.
