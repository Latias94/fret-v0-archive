# Fret Node Paint Root Cached Edge Build State Clip Ops Adapter v1 - Closeout Audit

Date: 2026-05-25
Status: Historical (closed and superseded)

## Verdict

This lane separated cache-local clip-stack construction and temporary-op merge policy from
build-state completion bookkeeping. It preserved behavior, including the trailing `PopClip`
sentinel. The retained implementation was later deleted with the retained canvas island.

## Shipped Contract

- `paint_root_cached_edge_build_state_initial_clip_ops` owned initial `PushClipRect`/`PopClip`
  construction.
- `paint_root_cached_edge_build_state_merge_temp_ops` owned insertion before the trailing pop.
- `finish_build_state_step` retained `next_edge` bookkeeping and delegated clip policy.
- Source-policy coverage ensured the bookkeeping module did not reconstruct the low-level clip
  protocol.

The durable conclusion is to keep sentinel-sensitive scene-op protocols behind one small helper;
callers should own workflow state, not reproduce vector-layout invariants.

## Historical Evidence

Commit `4b2921c9a5` contains the implementation and closeout state. Historical anchors were:

- `ecosystem/fret-node/src/ui/canvas/widget/paint_root/cached_edges/build_state/clip_ops.rs`
- `ecosystem/fret-node/src/ui/canvas/widget/paint_root/cached_edges/build_state/ops.rs`
- the focused source-policy test in `ecosystem/fret-node/src/lib.rs`

Recorded closeout validation:

- `cargo test -p fret-node --features compat-retained-canvas paint_root_cached_edge_build_state_clip_ops_adapter`
  passed.
- `cargo fmt --package fret-node` passed.
- Default and `compat-retained-canvas` `cargo check -p fret-node` passed.
- `python3 tools/check_layering.py` and `git diff --check` passed.

No behavior change was intended or reported. These gates describe deleted historical code.

## Supersession And Scope

Temporary scene construction, replay sinks, cache keys, route inputs, and overlay routing stayed
outside this slice. Commit `575c57921d` removed the retained canvas sources. The canonical successor
is `docs/workstreams/fret-node-retained-exit-and-parity-seams-v1/CLOSEOUT_AUDIT_2026-05-28.md`.
