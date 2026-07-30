# Fret Node Paint Root Cached Edge Label Build State Adapter v1 - Closeout Audit

Date: 2026-05-25
Status: Historical (closed and superseded)

## Verdict

This lane isolated cached edge-label build-state host, services, and scale inputs behind a named
adapter without reopening the already-closed cached-edge route slice. The retained implementation
was later deleted with the retained canvas compatibility island.

## Shipped Contract

- `PaintRootCachedEdgeLabelBuildStateCx` expressed only the inputs needed to initialize and
  budget-step edge-label build state.
- The retained `PaintCx` binding alone read `app`, `services`, and `scale_factor`.
- Single-rect and tiled label route helpers stopped reading those retained fields directly.
- Source-policy coverage locked the label adapter/binding split and prevented edge routing from
  drifting back into this lane.

The durable conclusion matches the edge slice: context extraction belongs at one explicit binding
edge, while route helpers depend on a minimal capability contract.

## Historical Evidence

Commit `582e1e38bb` contains the implementation and closeout state. Historical anchors were:

- `ecosystem/fret-node/src/ui/canvas/widget/paint_root/cached_edges/label_build_state_adapter.rs`
- `ecosystem/fret-node/src/ui/canvas/widget/paint_root/cached_edges/label_build_state_retained_cx.rs`
- `ecosystem/fret-node/src/ui/canvas/widget/paint_root/cached_edges/labels/single.rs`
- `ecosystem/fret-node/src/ui/canvas/widget/paint_root/cached_edges/labels/tiled.rs`
- the focused source-policy test in `ecosystem/fret-node/src/lib.rs`

Recorded closeout validation:

- `cargo test -p fret-node --features compat-retained-canvas paint_root_cached_edge_label_build_state_adapter`
  passed.
- `cargo fmt --package fret-node` passed.
- Default and `compat-retained-canvas` `cargo check -p fret-node` passed.
- `python3 tools/check_layering.py` and `git diff --check` passed.

These results are historical; the feature, test, and retained modules were subsequently removed.

## Supersession And Scope

Temporary scenes, clip ops, replay, cache keys, edge routing, and overlays remained separate.
Commit `575c57921d` removed all retained canvas sources. The canonical successor is
`docs/workstreams/fret-node-retained-exit-and-parity-seams-v1/CLOSEOUT_AUDIT_2026-05-28.md`.
