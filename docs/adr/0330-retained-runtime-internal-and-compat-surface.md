# ADR 0330: Retained Runtime Internal and Compat Surface

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "amended_by": [
    "0338"
  ]
}
-->

vNext amendment note (2026-07-23): ADR 0338 preserves the retained engine as an internal mechanism
while relocating package ownership; ADRs 0334, 0336, and 0342 govern its public escape hatches and
code-free products. The final in-tree retained widget compatibility feature and `FixedSplit` helper
are deleted; declarative composition is now the only supported authoring route.

Status: Accepted

## Context

Fret has always had two related but different UI concepts:

- a retained `UiTree` runtime substrate that owns layout, hit testing, focus, paint state,
  invalidation, and renderer-facing orchestration;
- a declarative authoring surface (`Render`, `RenderOnce`, `IntoElement`, `ElementContext`,
  `AnyElement`) that rebuilds the element tree while externalizing cross-frame state by stable
  identity.

ADR 0066 already states that retained widgets (`UiTree` + `Widget`) are an internal hosting
mechanism, not the component ecosystem authoring model. The remaining risk was that
`crates/fret-ui` still exported `Widget`, `EventCx`, `LayoutCx`, `PaintCx`, and sibling retained
contexts from the crate root by default. That made retained authoring look like the stable public
API even after the retained bridge and several retained component paths were deleted.

This also created an architectural conflict for low-level surfaces such as `fret-node`: its legacy
retained canvas/editor implementation used to need runtime contexts while the rest of the node graph
surface was already declarative-first and should not teach retained widget authoring. That
compatibility island has now been deleted; the supported node graph authoring surface is
binding/controller/declarative composition.

The GPUI/Zed reference split supports the same direction: `repo-ref/zed/crates/gpui/src/element.rs`
exposes `Render`, `RenderOnce`, `Element`, `IntoElement`, and `AnyElement` as the authoring model,
while component ecosystems compose above that instead of exposing an arbitrary retained widget
trait as the default component API.

## Decision

1. Retained runtime stays.
   - `UiTree`, retained nodes, retained invalidation, layout, hit-test, focus, paint, and prepaint
     mechanisms remain valid inside `crates/fret-ui`.
   - Frame Pipeline v2 and diagnostics may continue to store runtime state on retained nodes where
     that is the current mechanism owner.

2. Retained widget authoring is not the default public authoring surface.
   - `Widget`, `EventCx`, `CommandCx`, `CommandAvailabilityCx`, `LayoutCx`, `PrepaintCx`,
     `PaintCx`, and `SemanticsCx` must not be exported from the default `fret-ui` root surface.
   - No compatibility feature or low-level root adapter may re-export those authoring names.

3. Declarative authoring is the ecosystem contract.
   - Component and recipe crates author through `Render` / `RenderOnce` / `IntoElement`,
     `ElementContext`, headless engines, pure policy kernels, and explicit mechanism helpers.
   - New reusable UI primitives must not require downstream crates to implement retained
     `Widget`.

4. Compatibility islands are deleted rather than supported.
   - `fret-ui` defines no `compat-retained-widgets` feature and exports no retained widget authoring
     adapter.
   - The last in-tree retained split helper is replaced by declarative `Flex` composition; no
     first-party example teaches direct retained node construction.
   - `fret-node` likewise has no retained canvas compatibility island or
     `compat-retained-canvas` feature.

5. Shared mechanism contract types can remain public.
   - `Invalidation` and `CommandAvailability` are still public mechanism data types because they
     are consumed by declarative hosts and command/invalidating mechanisms outside retained widget
     authoring.
   - If future audits prove these types are still too coupled to `widget.rs`, move their
     definitions to a neutral mechanism module before changing their public path.

## Consequences

- The default app/component story now matches the documented declarative-only ecosystem boundary.
- Retained runtime work can continue without forcing every ecosystem crate to treat `Widget` as a
  stable authoring contract.
- `fret-node` now uses binding/controller/declarative composition for supported UI authoring; the
  legacy retained canvas feature and node-local retained widget island were deleted.
- New component crates and first-party examples must compose declarative elements rather than
  introduce a retained widget adapter.

## Implementation Notes

- `crates/fret-ui/src/lib.rs` keeps `CommandAvailability` and `Invalidation` on the default root
  surface while leaving `Widget` and retained contexts crate-private.
- `crates/fret-ui/src/fixed_split.rs` and `fret-ui/compat-retained-widgets` are deleted; the
  linked-cursor example uses declarative `Flex` composition instead.
- `ecosystem/fret-node/Cargo.toml` no longer defines `compat-retained-canvas`, and
  `ecosystem/fret-node/src/ui/canvas` now contains only supported declarative-surface support
  modules such as geometry, route math, spatial lookup, and resize handle types.
- `ecosystem/fret-node/src/surface_policy_tests.rs` locks the retained exit by checking that the
  feature, raw retained transport queue, and retained widget source island stay removed.
- `docs/workstreams/retained-public-surface-exit-v1/` is the historical record of the
  feature-gated transition; U9a owns fail-closed retained authority and U9b owns the final generic
  element-state deletion.
- The broader six-cut convergence plan is tracked by
  `docs/workstreams/fearless-architecture-convergence-v1/`.

## References

- `docs/adr/0066-fret-ui-runtime-contract-surface.md`
- `docs/adr/0028-declarative-elements-and-element-state.md`
- `docs/adr/0039-component-authoring-model-render-renderonce-and-intoelement.md`
- `docs/adr/0327-frame-pipeline-v2-and-view-boundaries.md`
- `docs/shadcn-declarative-progress.md`
- `docs/adr/0336-owned-runtime-code-and-code-free-retention.md`
- `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`
- `crates/fret-ui/src/lib.rs`
- `ecosystem/fret-node/Cargo.toml`
- `repo-ref/zed/crates/gpui/src/element.rs`
