# U26: unrelated image replacement and fixed external viewport

Date: 2026-11-01. Base: `4903e4bb75f5b44908227860a28fe6b20cb1f6dd`.
Status: final image/viewport functional acceptance and bounded independent source review PASS.
Observed encoding/upload gaps remain open; U26-U29 are not complete.

The opt-in unrelated-image scenario uses workload 8 / schema 9. One probe-owned image starts as
64x32 red, then alternates 128x32 green and 64x32 red through the existing concrete Renderer
registration/update owners. Every replacement uploads actual bytes through UploadedRgba8Image's
normal region writer and retains a copyable texture for test-only readback. Aligned row sizes
make source/write bytes exactly 16,384/8,192. Stream sequence, accepted replacement count and
actual renderer registry generation remain distinct facts.

A separate fixed 64x32 external render target has cyan/yellow/blue/white quadrants, registered
once and presented through an ordinary ViewportSurfaceProps row at y80..120. It never references
the unrelated image. The backend owns both resources and unregisters them before target release.
No new public image-readback or authoring API is proposed. Two scalar fields on the existing
RenderPerfSnapshot expose the owner's current image/target registry generations, including both
last-frame and aggregate snapshot construction; they are not accumulated event counters.

Native admission uses an explicit pending command carrier, separate from authoring observations.
It rejects another pending request, applies the real upload/update before inner UI rendering,
and freezes the actual result on that RenderFrame. Matching completion checks request identity,
sequence, dimensions and bytes. Diagnostics additionally require actual image-generation delta
N relative to the initial frame and fixed-target generation delta zero. A diagnostics-off receipt
leaves both generation observations absent rather than fabricating them. Upload CPU work belongs
to the native render/redraw interval and is also recorded separately.

Before implementation, freeze two two-request correctness cycles with actual frame N+2, exact
unchanged complete Workbench pixels and fixed viewport samples, separate direct texture copies
proving every changed image byte, and final unregister/text-zero/close/exit. Texture-copy witnesses
do not call Renderer or replace its caches; their extra queue work is test-only evidence, not
native input latency. Existing whole-encoding/chunk work and cache observations remain uncensored.
No zero-cost budget or selective-cache optimization is assumed. Native schema 9 surface export,
complete memory/in-flight retirement, virtualization/recovery and U26-U29 remain open.

## Actual checkpoints and measurement boundaries

Compile01 uses a nonexistent AlphaMode root re-export; the existing fret-core owner fixes the
import. No test executes in 01. Report02 passes two matching-frame/failed-observation tests.
Required hardware03 passes four replacement requests with six UI readbacks and six separate
source-texture copies. It also exposes image-generation-only whole-encoding misses. V4 adds one
unchanged presentation control after the four requests, with unchanged state/source/generations.
Hardware04 passes seven UI readbacks/seven copies; the four requests remain actual frame N+2.
The control is not a fifth replacement or an input-latency sample.

Direct source copies prove uploaded bytes in the owned texture, and actual diagnostics prove
registry generation changes. Those observations alone do not prove the renderer selects the
right registered view. V5 therefore adds a separate required-adapter projection test through the
actual same ImageId, initially and after each of four replacements. Five independent projections
and readbacks verify the green/red registry views. They never run inside the UI/cache campaign,
so they do not replace its warmed scene state. Hardware13 passes this additional witness. The only
v4/v5 changes are the test-only probe ImageId getter and this second test; production/owner paths
remain exact. No public framework readback API or extra Renderer is added to the UI campaign.

For the fixed 320x240/32-mounted-row hardware04 case, all four replacements report only miss
reason 0x80 (images_generation_changed): zero whole-cache hits, one miss, 33 quads/66 texts/one
viewport encoded. Actual image owner generations are 2/3/4/5 and target generation stays 1. Aligned
image upload counters and explicit fixture payloads agree at 16,384/8,192 bytes alternately. The
unchanged control frame 7 hits once, misses zero and encodes no ops, establishing a counterfactual
without changing any resource. Both paths nevertheless request 48,848 geometry-write payload
bytes: 20,592 quad instances, 17,152 text paint, 240 viewport vertices and 10,864 glyph instances.
The resident fallback reports missing payload. No chunk-key/payload cache entry is admitted in
this fixture. These are observed whole-key and resident-upload gaps, not accepted U28 locality.
No cache key or reuse behavior is changed to make the workload cheap.

The raw diagnostic microseconds are test-profile observations, not a release timing comparison.
Requested GPU buffer-write payload bytes do not count all allocator copies or memory traffic.
Source-copy witnesses add test-only queue work after each UI completion; standalone projections
add separate submissions. Neither is silently charged as a native logical update or excluded
from a claimed performance result. The same renderer/shader/readback implementation can produce
common errors; this is not an external pixel golden or independent GPU implementation.

The fixed viewport is a probe-produced same-Device target, not external zero-copy ingestion.
Exact no-change UI pixels, actual changed source/registered pixels, fixed-target generation and
zero registered image/target/Text before release prove bounded correctness. Registry zero and
synchronous completed readbacks do not establish full GPU allocations or in-flight retirement.
Console preflight 2026-11-01T03:41:50Z remains locked; no native CLI schema 9 surface export is run.

## Affected acceptance and review

| Parent executed check | Outcome |
| --- | --- |
| Original import compile01 | FAIL before test execution; retained |
| Matching-frame report02 | Two PASS |
| Original UI/source hardware03; unchanged-control hardware04 | One PASS each; six/six then seven/seven readbacks |
| v4 required fonts/manifest hardware05 | Ten PASS |
| Complete renderer library06 | 270 PASS, no skips |
| v4 facade/heap07 and unprofiled08 | 117 PASS each, 14 manual skips each |
| v4 strict lint09, format10, layering11, topology12 | PASS |
| Separate registered-view witness13 | One PASS; five projections/readbacks |
| Final-v5 all required hardware14 | Eleven PASS, 35 unselected |
| Final-v5 facade/heap15 and unprofiled16 | 117 PASS each, 15 manual skips each |
| Final-v5 strict all-target owner/consumer lint17; format18 | PASS |
| Own-base surface19 / inherited workstream20 | PASS / unchanged 14-category FAIL |
| Debt/ADR/state/skills/teaching/whitespace21-26 | PASS before final document sealing |

V5 changes only the two app test locations; renderer06 and layering/topology11-12 retain their
exact-owner/source scope and are not recounted as new runs. No UI/host owner source changes;
their earlier full results remain historical. Cargo is serial with one build job, Rust 1.92,
locked/offline, disabled incremental and the shared main target. Only fret-ui test/dev debug
symbols are omitted. Required hardware runs serially; ordinary acceptance uses two test threads.
No dependency, toolchain, font tuple, scanner, rule or policy-baseline change.

Independent Codex review finds no confirmed P0-P2 in all sixteen source deltas and nine necessary
supporting base files/sections. Twenty of these 25 read paths belong to the 836 named source/build/
asset inputs; five renderer resource/registry/backend files are outside that finite inventory and
match base. The review preserves v1-v5 identities and the two test additions, reads no parent
validation logs or worker reports, and does not attest runtime PASS. Parent checks all 836 named
inputs, sixteen final source snapshots and all 25 reported review hashes separately. A finite
inventory and bounded review do not establish complete external/shader/binary provenance.
All four agents are closed.

New diagnostic scalar and optional backend/report storage changes the source/executable cost
tuple even for existing scenarios. Neither the passing correctness suite nor the observed cache
counterfactual admits release timing, complete allocator/copy/live sets or a U29 disposition.
The [raw evidence receipt](evidence/u26-unrelated-image-2026-11-01/README.md) preserves original
failure01, actual registry/pixel witnesses, uncensored work observations and source-only review.
