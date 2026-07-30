# Fret Node Paint Root Cached Edge Build State Adapter v1 - Closeout Audit

Date: 2026-05-25
Status: Historical (closed and superseded)

## Verdict

This lane isolated cached-edge build-state host, services, and scale inputs behind a named adapter.
It deliberately excluded edge-label routing and cache-local scene policy. The retained
implementation was later deleted with the entire retained canvas compatibility island.

## Shipped Contract

- `PaintRootCachedEdgeBuildStateCx` expressed only the inputs required to initialize and budget-step
  cached-edge build state.
- The retained `PaintCx` binding alone read `app`, `services`, and `scale_factor`.
- Single-rect and tiled edge route helpers stopped reading those retained fields directly.
- Source-policy coverage locked the adapter/binding split and guarded edge-label routing as a
  separate operation family.

The durable conclusion is that route helpers should consume a capability-shaped input contract;
runtime context field access belongs at one explicit binding edge.

## Historical Evidence

Commit `38af47d613` contains the implementation and closeout state. Historical code paths were:

- `ecosystem/fret-node/src/ui/canvas/widget/paint_root/cached_edges/build_state_adapter.rs`
- `ecosystem/fret-node/src/ui/canvas/widget/paint_root/cached_edges/build_state_retained_cx.rs`
- `ecosystem/fret-node/src/ui/canvas/widget/paint_root/cached_edges/edges/single.rs`
- `ecosystem/fret-node/src/ui/canvas/widget/paint_root/cached_edges/edges/tiled.rs`
- the focused source-policy test in `ecosystem/fret-node/src/lib.rs`

Recorded closeout validation:

- `cargo test -p fret-node --features compat-retained-canvas paint_root_cached_edge_build_state_adapter`
  passed.
- `cargo fmt --package fret-node` passed.
- Default and `compat-retained-canvas` `cargo check -p fret-node` passed.
- `python3 tools/check_layering.py` and `git diff --check` passed.

These gates are historical evidence; the feature, test, and retained modules no longer exist.

## Supersession And Scope

Edge-label route inputs, temporary scenes, clip ops, replay, cache keys, and overlays were not part
of this lane. The first three became separate closed slices. Commit `575c57921d` then removed all
retained canvas sources. The canonical successor is
`docs/workstreams/fret-node-retained-exit-and-parity-seams-v1/CLOSEOUT_AUDIT_2026-05-28.md`.
