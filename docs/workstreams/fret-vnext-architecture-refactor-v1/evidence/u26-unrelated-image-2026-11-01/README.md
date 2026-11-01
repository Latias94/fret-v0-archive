# Unrelated image replacement and fixed viewport - 2026-11-01

Base: `4903e4bb75f5b44908227860a28fe6b20cb1f6dd`.
Outcome: **bounded image/viewport correctness, affected functional acceptance and independent
source review PASS; own-base surface PASS; inherited workstream surface FAIL in 14 categories**.
Observed encoding/upload gaps remain open. The
[progress note](../../U26_PROGRESS_2026-11-01_UNRELATED_IMAGE.md) records exact contracts and scope.

Archive: `raw-validation.zip`, 262 entries, 1,019,905 bytes; SHA-256
`f1e60628ee2efbcba99caf2327e82d27caf0e13de1ae677151d52bcd7cc4fcfa`. ZIP CRC and each content entry byte
length/SHA-256 match the embedded manifest. All 34 original command outcomes retain argv,
controlled environment, streams and exact exit codes. [Archive metadata](archive-info.json)
records identity and scope. The pre-identity receipt body is archived separately; packaging-only
checks remain in `post-package-validation/` beside the ZIP.

The real backend owns one registered image, alternates actual green 128x32/red 64x32 replacements,
and preserves a separate fixed quadrant viewport. Four requests retain actual frame N+2 and
aligned upload bytes 16,384/8,192. Existing diagnostic snapshots export actual image/target owner
registry generations, distinct from accepted sequence; diagnostics-off receipts omit those deltas.
Matching-frame logical completion rejects wrong/missing input/state/bytes/generation even while
physical completion remains counted. Source payload ownership moves once into the pending carrier.

Required hardware03 passes six UI readbacks and six direct source copies. Hardware04 adds a
separate final unchanged presentation control: seven UI frames/readbacks and seven separate source
copies, with no extra Renderer call inside the UI/cache campaign. Every setup UI RGBA byte and
fixed viewport quadrant stays unchanged, while actual image bytes and registry generations change.
Source copies alone do not prove registered view selection. A second required test13 therefore
samples the actual same ImageId at initial red and four replacements: five standalone Renderer
projections/readbacks, separate from the UI/cache campaign. It shares fixture/renderer/shaders/
readback implementation and checks projection interiors, not arbitrary edges/filtering/UV/object
identity or an external golden. Final unregister reaches zero registered images/targets and Text
before acknowledgment, target/renderer destruction and consuming exit. This is registry/resource
correctness, not full GPU allocations or in-flight lifetime proof.

The cost observation remains uncensored: each changed frame has image-generation-only miss 0x80,
zero whole-cache hits and 33 quad/66 text/one viewport ops encoded. The final unchanged control has
one hit, zero misses/encoded ops. Both paths still request 48,848 geometry-buffer write bytes:
20,592 quad-instance +17,152 text-paint +240 viewport-vertex +10,864 glyph-instance bytes, with missing
resident payload fallback. No chunk key/payload cache is admitted. These fixed 320x240/32-row,
test-profile observations expose current whole-key and upload gaps; no key/reuse policy is changed.
They do not establish release timing, a cost budget, allocator copies or physical memory traffic.

Original compile01 fails on an incorrect AlphaMode import;02 fixes the existing owner path and
passes two report tests. No tests execute in 01. Original03 remains the six-frame result. V4 adds
the unchanged control; v5 adds only the test getter and registered-ID witness. No original result
is relabeled as the later source version.

| Parent executed check | Outcome |
| --- | --- |
| Import compile01 / report02 | Original FAIL before tests / two PASS |
| Required hardware03 / unchanged-control04 | One PASS each; original six-frame / later seven-frame UI cases |
| v4 required font/manifest05 | Ten PASS |
| Renderer library06 | 270 PASS, no skips |
| v4 consumers07/08 | 117 PASS each, 14 manual skips each |
| v4 strict lint09,format10,layering11,topology12 | PASS |
| Standalone registered-ID13 | One PASS, five projections/readbacks |
| Final-v5 required hardware14 | Eleven PASS, 35 unselected |
| Final-v5 heap15/unprofiled16 | 117 PASS each, 15 manual skips each |
| Final-v5 strict lint17/format18 | PASS |
| Own-base surface19 / inherited20 | PASS / unchanged 14-category FAIL |
| Debt/ADR/state/skills/teaching/whitespace21-26 | PASS before final document sealing |
| Sealed own-base27 / inherited28 | PASS / unchanged 14-category FAIL |
| Sealed debt/ADR/state/skills/teaching/whitespace29-34 | PASS |

Independent Codex source review finds no confirmed P0-P2 in all 16 source deltas and 9 supporting base
files/sections. Twenty of 25 read paths belong to 836 named local inputs; five base-identical renderer
resource/registry/backend files sit outside that finite inventory. The reviewer preserves v1-v5
identity, reads no parent validation logs or worker reports, and does not attest runtime PASS.
Parent separately checks all 836 inputs, 16 final source snapshots and 25 reported review hashes. A finite
inventory and bounded review are not complete external/shader/binary provenance. All agents close.

Rust 1.92, locked/offline, one build job, disabled incremental and the shared target are used. Only the
named fret-ui test/dev debug symbols are omitted. Hardware is serial; ordinary tests use two
threads. No dependency/font/scanner/rule/baseline changes. V5 test-only changes retain earlier
exact-owner renderer/layering/topology results as historical scope, not new executions. New scalar
and optional-owner/report storage requires fresh source/executable cost controls for all scenarios.
The viewport is probe-produced on the same Device, not external zero-copy ingestion evidence.
Console preflight remains locked at 2026-11-01T03:41:50Z; no native CLI schema 9 surface export is
attempted. Test-only copies/projections add separate queue work and supply no native input latency.
Complete virtualization/recovery/scales, release timing, allocation/copy/live sets and U26-U29
remain open.
