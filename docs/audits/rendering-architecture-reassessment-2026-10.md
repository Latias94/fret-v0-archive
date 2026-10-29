# Rendering Architecture Reassessment — 2026-10-29

## Scope and confidence

Read-only baseline: Fret `38fe6397f542007dced10b84077baed46f4dc6c1`, local Zed `7f9a39a9c08373dcc62599906f8dc335d358d7c4`.
Source paths below describe those revisions; later implementation may move them.
No build, GPU capture, benchmark, or comparative latency campaign ran for this assessment.
Code paths are verified observations; their runtime impact and product value remain hypotheses to test.

The decision is to retain the framework's characterized assets and replace expensive update/publication/scene mechanisms where evidence warrants it.
An independent framework remains worth a bounded product experiment, not an unlimited migration justified by sunk cost.
The executable direction is [the revised plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md); [ADR 0345](../adr/0345-incremental-window-products-and-scene-execution.md) owns the new cross-layer contract.

## Findings

| Observation | Evidence at the baseline | Consequence and limit |
| --- | --- | --- |
| Partial placement authoring enumerates physical elements, recursively clones the preserved shell, and mounts a detached replacement. | `crates/fret-ui/src/publication.rs`: `republish_partial_placement`, physical-element collection near line 1546, shell capture near line 2294, detached mounting near line 559. | User rendering may be local while framework publication work remains Window-sized. Virtual-row transfer is a real exception; atomic visibility is not disproved. |
| Every current-product dispatch/layout/paint phase calls retained inventory. Placement validation walks each parent chain. | `crates/fret-ui/src/publication.rs`: `with_current_product_phase`; `crates/fret-ui/src/authoring.rs`: `placement_authoring_catalog_is_exact`. | Dynamic scans persist outside inner cache hits. Parent checking is O(placements × depth), quadratic for a chain. Replace proof maintenance, not safety guarantees. |
| The new native path creates a fresh Scene and submits FlatCompat without ingesting previous paint recording. | `crates/fret-host-winit/src/lifecycle_port.rs`: `render_window_frame`; `crates/fret-ui/src/publication.rs`: `paint_window`; `crates/fret-ui/src/tree/ui_tree_view_cache.rs`: `ingest_paint_cache_source`. | Nonempty old paint ranges cannot replay on this path. This does not invalidate internal text/layout caches or characterize legacy drivers. |
| Authoritative chunk assembly accepts restricted resource-free quad or vertex-color streams and rejects mixed streams. | `crates/fret-render-wgpu/src/renderer/render_scene/frame_assembler.rs`: `evaluate_support`; `scene_chunk_encoding_cache.rs`: `encode_scene_chunk_entry_payload`. | Common editor mixtures are not closed. U18 already acknowledges this; U12 correctly claims only the render/host boundary. |
| Text allocates a new paint index per operation and clips draws to tight label bounds; batching requires equal paint index and scissor. | `crates/fret-render-wgpu/src/renderer/render_scene/encode/draw/text.rs`; `encode/state.rs`: `push_text_draw`. | Adjacent text can fragment batches even with compatible GPU resources. Shader per-instance paint support makes this worth a focused differential experiment. |
| Chunk encoding is assembled before the whole-frame cache lookup; RenderPlan compilation repeats after encoding hits. | `crates/fret-render-wgpu/src/renderer/render_scene/encoding_cache.rs`: `acquire_scene_encoding_from_chunk_payloads_for_frame`; `render_scene/execute.rs`. | A cache-hit counter does not describe total saved work. |
| Text glyph instances still upload as whole streams; chunk keys include global image/target generations. | `crates/fret-render-wgpu/src/renderer/geometry_upload.rs`; `scene_chunk_encoding_cache.rs`: `SceneChunkEncodingContext`. | Measure bytes and unrelated-resource invalidation. Full upload alone is not a defect. |
| Shared pixel helper selects FlatCompat. | `crates/fret-render-wgpu/tests/support/mod.rs`: `render_scene_rgba8_with_format`. | Existing visual tests are reusable oracles, but passing them alone cannot prove the new frame path. |

## GPUI comparison

The pinned local reference separates ephemeral Element execution from retained state, supports explicit cached Views, and reuses interaction products as well as paint.
See `repo-ref/zed/crates/gpui/src/element.rs`, `view.rs`, and `window.rs` (`reuse_prepaint`, `reuse_paint`).
Its dirty/rebuild decision is distinct from a presentation request.

`repo-ref/zed/crates/gpui/src/scene.rs` and `bounds_tree.rs` assign ordering from conservative overlap and batch typed primitive streams.
Special explicit paint layers require non-overlapping contents; that precondition cannot be copied onto Fret's general layers.
Backdrop and custom-effect requirements also prevent treating all Fret primitives as freely reorderable.

GPUI Scene replay reinserts cached primitives, and `repo-ref/zed/crates/gpui_wgpu/src/wgpu_renderer.rs` writes whole instance arrays before drawing the complete batch sequence.
It is not a zero-upload or dirty-rectangle renderer.
The comparison supports testing a simpler assembly path; it does not prove comparative throughput.

Zed's [rendering rationale](https://zed.dev/blog/videogame) and [ownership discussion](https://zed.dev/blog/gpui-ownership) were consulted on 2026-10-29 as design context.
The rendering article describes a historical focus on editor primitives; current behavior claims above come from the pinned source instead.

## Plan reassessment

U18 already names text/images, resource closure, and normal FlatCompat retirement.
Its missing acceptance dimension is the whole UI-to-host-to-renderer path and total cost, rather than the existence of a typed class ledger.
U24a already supplies an early packaged consumer checkpoint; earlier source-level and actual-GPU feedback should supplement it, not replace registry independence.

ADR 0337 formerly required completing the in-process patch disposition even when no enabled profile shipped.
The former `U25 -> U10b -> U11b -> U24b -> U17` release dependency made optional functionality mandatory engineering work.
The revised scope preserves owner/cancellation/retention/target safety and supervised restart, while keeping the patch machinery disabled and deferred.
Retained-UI Extension replacement still requests restart before Closing until a future structural coordinator is proven.

The external plan's fixed 2026-10-10 decision date was already stale at this audit.
Its registry V1-to-V2 proof remains downstream of U17; pre-release product experiments and the formal published-consumer claim must be recorded separately.

## Assumptions for execution

| Assumption | Confidence / evidence | If wrong |
| --- | --- | --- |
| The existing vNext lane remains the execution owner. | Confident: its WORKSTREAM.json is active and the user authorized redesign. | Resolve lane authority before adding a second plan. |
| Breaking interfaces are acceptable; correctness outcomes still matter. | Confident: user authorization and current experimental positioning. | A compatibility promise would require a different migration budget. |
| CPU update/publication work is a material optimization candidate. | Likely: verified work paths, no timing campaign. | U26 may move priority to shaping, submission, GPU effects, or scheduling. |
| Existing text/focus/render tests are useful characterization assets. | Confident: owning suites and U12 historical audit. | Refresh failing baselines explicitly; never claim this audit reran them. |
| Fully persistent GPU geometry is not yet justified. | Confident about evidence gap; GPUI also writes complete streams. | A measured upload bottleneck can authorize a bounded residency slice. |

## First falsification

Use an actual new-host wgpu Window containing fixed chrome, visible text/icon rows, a local changing panel, an overlay, and an embedded render target.
Compare unchanged presentation, one local edit, scroll, global resize, unrelated image churn, and a second Window.
Record work counters and stage timings on a frozen build/machine tuple, including diagnostics-off cost.
If implementation complexity grows without improving the agreed outcome, stop that optimization and retain the simpler measured alternative.
