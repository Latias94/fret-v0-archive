# Global Theme and responsive resize - 2026-11-01

Base: `833f2485d6fcb9b32fed7d51fb0646bfbfc9ade6`.
Outcome: **CPU/report, required hardware, consumers, strict lint and bounded source review PASS;
own-base surface PASS; inherited workstream surface FAIL in 14 categories**.

Archive: `raw-validation.zip`, 194 entries, 630,047 bytes; SHA-256
`be4846c150f13e766f338508ae287314113e026931aabfb3c9af9f48f93a8164`. ZIP CRC and every content entry byte
length/SHA-256 match the embedded manifest. All 27 original command outcomes retain argv,
controlled environment, streams and exact exit codes. [Archive metadata](archive-info.json)
records identity and scope. The pre-identity receipt body is archived separately; packaging-only
checks remain in `post-package-validation/` beside the ZIP. The
[progress note](../../U26_PROGRESS_2026-11-01_GLOBAL_CHANGE.md) preserves the contracts and scope.

The four-request global-change cycle changes App-scoped THEME through an ordinary child control,
narrows the physical Window to 800x560, restores the base Theme and restores 960x640. Two cycles
use actual Theme content revisions (3,3,4,4,5,5,6,6), font sizes 13/19, line heights 16/26, actual
control counts and renderer metrics revisions as distinct facts. The root reads the Resource and
is invalidated without a root Entity mutation. Observations and script expectations never author
the View. Corresponding-frame reporting rejects stale-size/revision stamps, wrong/missing state
and later-state repair, while consuming physical completion even on semantic failure.

Four independent Renderer reference submissions cover two themes at two sizes. Ten authored
lifecycle completion/readbacks consist of initial/setup plus eight requests, bound to actual
RenderFrame N+2. Every fully visible row has literal bullet and right-label bands with exact
font/paint/geometry pixels; right labels must relocate exactly 160px across resize. Fixed left
region x0..480/y80..550 stays byte-exact under same-Theme resize, and base-wide restoration
compares every RGBA byte below y80. Reference fonts/metrics/shaper/renderer/readback are shared
implementations, so common errors may agree. They are not an external raster golden. Only solid
interior samples permit one transfer-rounding value. Final close reaches zero renderer text blobs
before one release acknowledgment, target/renderer destruction and explicit consuming exit.
Present waits for completion, so in-flight retirement and complete memory remain unproven.

Original hardware03 fails at setup (300,80), where the row-top quad blends with its underlying
surface. The original pure-solid predicate was incorrect at antialiased boundaries. Final v3
compares the original x300 strip through every y80..H-2 scanline with independent literal quads,
including all boundary pixels, retaining interior pure-color checks. No tolerance, text crop,
script, actual geometry or point changes. Hardware04 and final full05 pass; original03 remains
failed with its exact source. The responsive right-label contract was strengthened before any
execution so stale wide UI cropped to narrow could not satisfy an unchanged-overlap oracle.

| Parent executed check | Outcome |
| --- | --- |
| CPU/report01 | Three PASS, 38 unselected |
| Early facade/heap02 before GPU registration | 115 PASS, 12 manual skips |
| Original required hardware03 | One FAIL; row-boundary reference assumption |
| Corrected literal hardware04 | One PASS Apple M4/Metal |
| Final all fonts/manifest hardware05 | Nine PASS, 33 unselected |
| Final facade/heap06 and unprofiled07 | 115 PASS each, 13 manual skips each |
| Strict all-target owner/consumer Clippy08 | PASS |
| Format09, layering10, topology11 | PASS |
| Own-base12 / inherited13 surface policy | PASS / unchanged 14-category FAIL |
| Debt/ADR/state/skills/teaching/whitespace14-19 | PASS before final document sealing |
| Sealed own-base20 / inherited21 | PASS / unchanged 14-category FAIL |
| Sealed debt/ADR/state/skills/teaching/whitespace22-27 | PASS |

No UI/host owner source changes. Prior full owner results retain their historical exact-owner
scope, rather than being counted as new executions. Current app consumers, required hardware
and all-target owner/consumer lint are newly executed. Rust 1.92, locked/offline, one build job, disabled
incremental and the shared target are used. Only fret-ui debug symbols are omitted for the named
test/dev profile. No dependency, font tuple, scanner, rule or surface-policy baseline changes.
Additional report/optional-owner storage requires a fresh source/executable cost tuple, including
for other scenarios. Source input identity does not attest an executable or all external inputs.

Console preflight remains locked at 2026-11-01T03:05:52Z, so no native CLI schema 8 OS-surface
receipt is produced. The native redraw association has source/synthetic ledger evidence and
separate offscreen behavior/pixel execution. No physical input/focus/scanout, full workload/scales,
release timing, complete allocation/copy/live sets or U26-U29 disposition is admitted.

Independent Codex review finds no confirmed P0-P2. It reads all 15 app deltas and 24 supporting
files/sections (39 paths): 36/830 named frozen inputs, plus app README and two base-identical
quad/clip shaders outside that finite manifest. It reads no parent logs or worker reports, and
its source-only conclusion does not attest runtime PASS. Parent checks all 830 named inputs and
all 39 reported hashes separately; unreviewed inputs are not thereby semantically reviewed. The
v2/v3 snapshot identities and unique boundary-predicate change remain explicit. All agents close.
