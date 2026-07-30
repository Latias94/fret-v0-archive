# Fret Node Paint Root Cached Edge Build State Temp Scene Adapter v1 - Closeout Audit

Date: 2026-05-25
Status: Historical (closed and superseded)

## Verdict

This lane moved cache-local temporary-scene creation out of cached edge and edge-label route
helpers and into build-state stepping. Clip-op merge policy remained a separate slice. The retained
implementation was later deleted with the retained canvas compatibility island.

## Shipped Contract

- `paint_root_cached_edge_build_state_temp_scene` owned fresh `fret_core::Scene` construction.
- Edge and edge-label step helpers created one fresh temporary scene per budgeted step and reused
  the existing finish/merge path.
- Single-rect and tiled edge and label route helpers stopped allocating or passing a local `tmp`
  scene.
- Source-policy coverage kept route helpers away from direct temporary-scene construction.

The durable conclusion is that scratch allocation shape belongs to the operation that consumes it,
not to each routing caller. The fresh-per-step invariant should remain explicit at that owner.

## Historical Evidence

Commit `dc5b07dc6d` contains the implementation and closeout state. Historical anchors were:

- `ecosystem/fret-node/src/ui/canvas/widget/paint_root/cached_edges/build_state/temp_scene.rs`
- `ecosystem/fret-node/src/ui/canvas/widget/paint_root/cached_edges/build_state/step.rs`
- the four `cached_edges/{edges,labels}/{single,tiled}.rs` route helpers
- the focused source-policy test in `ecosystem/fret-node/src/lib.rs`

Recorded closeout validation:

- `cargo test -p fret-node --features compat-retained-canvas paint_root_cached_edge_build_state_temp_scene_adapter`
  passed.
- `cargo fmt --package fret-node` passed.
- Default and `compat-retained-canvas` `cargo check -p fret-node` passed.
- `python3 tools/check_layering.py` and `git diff --check` passed.

These gates describe historical retained code and are not current commands for that surface.

## Supersession And Scope

Clip ops, replay, cache keys, route-input adapters, and overlays were excluded. Commit `575c57921d`
removed the retained canvas sources. The canonical successor is
`docs/workstreams/fret-node-retained-exit-and-parity-seams-v1/CLOSEOUT_AUDIT_2026-05-28.md`.
