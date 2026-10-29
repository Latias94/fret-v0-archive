# ADR 0009: Scene Ordering and Renderer Batching

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "amended_by": [
    "0345"
  ]
}
-->


## Upstream references (non-normative)

This document references optional local checkouts under `repo-ref/` for convenience.
Upstream sources:

- Vello: https://github.com/linebender/vello
- Zed: https://github.com/zed-industries/zed

See `docs/repo-ref.md` for the optional local snapshot policy and pinned SHAs.
Status: Accepted

## Context

Fret targets editor-grade UI composition:

- docking layouts with nested panels,
- engine viewports with UI overlays (gizmos, selection, drag previews),
- popups/menus/drag hints that must layer correctly,
- multi-window tear-off, where each window is composited independently.

In this environment, **draw order correctness** is a hard requirement. Any renderer optimization
that reorders draw operations can break expected layering (e.g. viewport overlays).

At the same time, we still want to batch for performance (instancing, atlas usage).

References:

- Fret display list contract (ordered ops):
  - `docs/adr/0002-display-list.md`
- Shape rendering semantics (SDF/border/shadow evolution):
  - `docs/adr/0030-shape-rendering-and-sdf-semantics.md`
- Zed/GPUI quad SDF + batching style (illustrative renderer design):
  - `repo-ref/zed/crates/gpui/src/platform/blade/shaders.wgsl`
- Vello encoding/recording separation (useful for thinking about renderer internals, not a drop-in backend):
  - optional checkout at `repo-ref/vello` (see `docs/repo-ref.md`)
  - `repo-ref/vello/doc/ARCHITECTURE.md`

## Decision

### 1) Source order defines the compositing result

`Scene` source order defines the reference visible result, including transparency and embedded viewport overlays.
ADRs 0009 and [0345](0345-incremental-window-products-and-scene-execution.md) permit a backend to choose a different execution order only when equivalent output is established.
The public source representation and internal batch structures may be replaced during vNext; visible dependency order remains the contract.

### 2) Batching follows dependencies

Adjacent compatible operations may merge.
Non-adjacent ordinary source-over primitives may merge or reorder only when conservative device-space coverage proves that crossing intervening operations cannot change pixels.
Coverage includes antialiasing, strokes, shadows, transforms, and sampling footprints; unknown coverage preserves source order.
Overlapping translucent primitives retain their ordering.
A material/type sort across the whole scene is not allowed.

Backdrop reads, effect/composite groups, non-source-over blends, unknown custom operations, and external producer synchronization form barriers unless their dependencies are explicitly proven.
Chunk boundaries alone are not barriers; a fragment cache may not silently reorder parent/child paint, overlays, or cursors.
The renderer retains an ordered reference execution for differential testing while the replacement is developed.

### 3) Clip and resource state participate in correctness

The effective clip/mask, render target, resource generations, and sampling/blend state must remain correct for every primitive.
Different tight coverage bounds do not necessarily imply different semantic clips; removing an optimization-only scissor requires equivalent pixels under the effective clip.
Changing a batch key is allowed when shader instance data already represents the varying values.

## Consequences

- Correct overlay composition (viewport + UI overlay, popups, drag hints) is guaranteed by the core contract.
- Renderer scheduling can improve through instancing and equivalence-proven batching; actual benefit requires workload evidence.
- `DrawOrder` is not a general-purpose sorting key; any internal scheduling key must preserve the dependency contract above.

## Future Work

- Formalize how `DrawOrder` should evolve (keep as internal/debug, or remove from the public contract).
  - Update: `docs/adr/0081-draworder-is-non-semantic.md`
- Define additional “stateful” ops (transform, opacity groups, layers) while preserving order semantics.
- Add a renderer test harness that verifies ordering for mixed primitives (quad + viewport + text).

### Note on “Vello as a renderer backend”

Vello is a 2D renderer with a strong internal layering:
`Scene` → `Encoding` → `Recording` → backend execution.
That separation is a useful reference for **how to structure renderer internals** (caching, replay, tests).

However, Fret’s public contract requires equivalent compositing across multiple primitive kinds
and embedded engine viewports (ADR 0007 / ADR 0015). A “single-scene consume-and-render” backend
is not directly compatible without treating it as an offscreen producer and then compositing its output
as an image/viewport surface within the ordered `SceneOp` stream.
