# U28: Authoritative closed mixed-manifest execution

Status: Bounded implementation with required-hardware offscreen pixels, reviewed source and
final runtime/lint gates. U26/U27/U28/U18a/U24a/U29 remain open.

Date: 2026-10-31 (Asia/Shanghai).
Source baseline: `93da91a563005e5ba48c57f4e6c61c496b922612`.

## Concrete input gap and selected path

Direct `RenderFrameSource::ChunkManifest` previously supported only its admitted homogeneous
resource-free payload classes. The new positive hardware test compiled against old production
and failed at runtime on Apple M4 / Metal: text/image/SVG resources require side tables and
the authoritative input was rejected before its draw. That original exit-100 record remains.

The renderer now retains existing fragment-payload execution for those admitted classes and
resolves other individually scope-closed entries into one temporary compact `Scene`. Entries
replay in manifest order with their exact `scene_origin`, preserving all operations and text
indices. An empty manifest is an ordinary clear-only frame. Source attribution and the complete
encoding key remain manifest-derived; `debug_scene: None` works and no diagnostic scene can
provide execution content. No host-selected policy, new public API, compatibility facade or
second cache is introduced. The native lifecycle still submits its original FlatCompat input.

The actual compact scene feeds existing text/SVG preparation, complete encoding cache,
RenderPlan, uploads and dispatch. Compact frames do not speculatively encode every entry into
payloads. The current payload owner clears live payload keys on that frame, so alternating
strategies may rebuild them. Warm complete-frame hits still pay replay and preflight. No timing,
allocation or net frame-cost improvement is inferred from this selection.

## Rejection and shared ownership boundaries

Before pipeline/resource preparation or warm cache lookup, the compact route checks every
entry's scope closure and finite placement, all current resource categories from existing
closure metadata, and the assembled scene's existing finite/structural validator. The resource
checks cover images, SVG sources, prepared paths, text shapes, materials, custom effects and
render targets through existing registry lookups. Missing image-mask sources cannot silently
become unmasked draws. These checks establish current availability, not complete lifetime or
cross-Window/device authority. In particular, existing best-effort text release can retain a shape
in its bounded cache; this is not proof of immediate logical text-release rejection.

Release-enabled ordered checks additionally cover the actual shared domains: FilterContent,
composite and path-clip content targets; composite/clip scissors; effect/composite mask-exclusion
state. Clip kind and effect mode determine the relevant domain. Rectangular and rounded clips
can remain active after an effect ends, as supported by the existing encoder. A first unified
LIFO check wrongly rejected that legal combination; the new fifth hardware test produces a
real runtime red before the repair. Invalid content-target/mask/scissor crossings still reject.
Non-finite composite opacity also rejects before preparation.

Required SVG image/icon raster preparation is checked against the exact existing transform,
scale, fit, raster-kind and font-sensitive key plus backing image view. Failed preparation rejects
before cache acquisition or returned commands. Earlier valid preparation may already have
queued uploads; no rollback protocol or recoverable public error API is claimed. Rejections
retain the renderer's existing panic boundary, which callers must treat as failed execution.

Independent source review found the original missing-resource, crossing-scope, non-finite
opacity and output-transfer test-oracle problems. The half-alpha readback now expects the
renderer's final sRGB encoding (approximately 188 per half-intensity channel, not 128), with a
one-byte quantization tolerance. A second reviewer identified the legal effect/clip over-rejection;
its follow-up closes the finding with no remaining source must-fix in the six-file scope.

## Local masked targets exposed by the new positive case

A properly nested effect/composite/triangular-path-clip case first failed in the common RenderPlan
validator. `MaskRef.viewport_rect` is absolute, while its destination had origin `(8,8)` and local
size `(32,32)`. The old validator compared absolute end 40 against local size 32. A separate
CPU regression also fails on that old validator. The corrected check subtracts destination
origin in a local copy and retains checked lower/upper bounds, size, mask-kind and overflow
rejection. It does not change pass or GPU data.

The same positive then reached an obsolete recorder assertion requiring a mask-composite
destination to equal the full `(96,80)` viewport. Existing quad UVs, per-pass render-space
uniforms, shader projection, absolute mask sampling and hardware scissor conversion already
support local targets. Removing precisely that assertion preserves the target-kind check and
allows the original inside/outside/following-output pixel case to pass. Both original failures
are retained; this is not an assertion-only acceptance without actual submitted pixels.

## Executed evidence

All commands use pinned Rust 1.92, one Cargo job and the existing shared target, with locked and
offline dependency resolution. The five new tests use the production backend's private mapping
from portable `RenderFrame`, retain exact manifest identity and supply no debug scene. They
require device/adapter creation, require Metal on macOS and integrated/discrete hardware,
submit actual command buffers, copy/map/read pixels, and assert polling and GPU validation.
They use an RGBA8 output with final sRGB transfer, fixed scale one and a magenta clear sentinel.

| Required-hardware test | Discriminating outcomes |
| --- | --- |
| Cold/warm mixed pixels | Three entries, nonzero origins, equal-order overlap, red image, green SVG, two varied alpha text paints, translucent final quad; byte-equal independent absolute-coordinate flat reference plus positive text/image/SVG/blend and clear samples. Warm full encoding hit and zero speculative payload encoding. |
| Independent effect/clip lifetimes | Backdrop and FilterContent, each with rect/rrect clips; visible content before/after effect pop, preserved clip, following unscoped output, and matching flat pixels. Four internal cases, not four registered tests. |
| Invalid/empty/admitted payload | Open/inherited and cross-entry cancellation, mask and target crossings, NaN/Infinity opacity and non-finite op/origin reject before text/SVG work; valid effect/composite/path-clip nesting reads back correctly; existing resource-free quad payload and warm hit remain; empty frame clears all sentinel channels. |
| Warm revoked resources | Image, image-mask and viewport are visible/warm before revocation; both exact warm manifest and earlier-cold-text/SVG directory reject without preparation afterward. |
| Required SVG preparation failure | Live malformed sources reject both image and mask-icon commands explicitly; a subsequent valid icon submits and reads back correctly. |

The final five-test fixed-font run passes on **Apple M4 / Metal**, with
`FRET_TEXT_SYSTEM_FONTS=0` and each logged font policy false. Bundled fonts are injected and Inter
selected explicitly. Ordinary library runs also permit system fonts without changing shared
process environment; a normal-system-font pass is not bundled-only source provenance.

The first broader run incorrectly imposed font policy zero on all 266 tests: 248 pass and 18
older system-font/rescan-dependent tests fail. Their original output remains. After removing the
new helper's ambient-policy requirement, the ordinary system-font suite passes 266/266. After
the final scope repair and fifth test, it passes **267/267, zero skips**. The eight debug-plan
validation cases, including shifted-mask underflow/overflow negatives, also pass in the focused
12-test run. No original failed run is rewritten as green.

Eight neighbor conformance binaries pass 21 tests with zero skips; these retain their original
flat-input scope. Older conformance helpers can return early when adapter creation fails, so
their runner pass counts must not be promoted to the stronger required-hardware guarantee of
these five new tests. The initial strict Clippy run finds two redundant clone calls on Copy
values in the new CPU test. Replacing them with direct copies leaves production hashes
unchanged; strict all-target renderer Clippy, format and the post-cleanup CPU test pass.
Repository graph/state checks are recorded with the final receipt.

A final direct prebuilt run repeats all five registered hardware tests with zero failures/skips,
actual Apple M4/Metal identities and five logged font policies false. Cargo compiler-artifact
metadata identifies executable SHA-256
`e1a31af1b520fb7a3dbc336a20c19677110c539ec36852b6a71f568a4e10f55d`.
All 458 explicitly inventoried Rust/WGSL/font/config inputs and that binary hash match before
and after. This is a scoped custody record, not complete transitive build-input attestation or
a frozen release-performance tuple. The six final source hashes match the independent
follow-up review, including the Copy-only cleanup. The [immutable raw receipt](evidence/u28-mixed-input-2026-10-31/README.md)
preserves original failures, reviews, command/environment records, final sources and custody.

## Remaining gates

This route and its readbacks are renderer new-input/offscreen evidence. They do not acquire or
present an OS surface, supply native presentation acknowledgement, or complete U18a. Native
publication must still provide a complete ordered directory covering every contribution. A full
mixed clip/mask/effect/AA/shadow matrix, nonempty filter/backdrop chains, viewport metadata
updates and external producer synchronization remain separately attributable work.

Full replay/preflight/transient allocations, payload churn, upload costs, unrelated registry
generation invalidation, resource updates/replacement, atlas/scale/device changes, two Windows,
pending presentation, abort/retirement/close and browser execution remain open. No release
timing/five pairs, complete memory/copy/live-set, product-investment or broad U28 claim follows.
