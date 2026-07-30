# Fret Node Retained Canvas Mirror Cleanup v1 - Closeout Audit

Date: 2026-05-27
Status: Historical (closed and superseded)

## Verdict

This lane made retained compatibility ownership explicit before deletion was considered safe. It
quarantined external model mirrors and removed a duplicate commit pipeline. The whole retained
canvas island was intentionally removed the following day, so these types are not current runtime
architecture.

## Shipped Contract

- Private `NodeGraphCanvasMirrors` owned the retained graph, view-state, and editor-config model
  mirrors instead of leaving them as top-level `NodeGraphCanvasWith` fields.
- Retained internals and crate tests crossed that named mirror boundary.
- Source-policy coverage rejected reintroduction of top-level mirror fields.
- The unused `commit_legacy` module and its `commit_ops_legacy`,
  `commit_transaction_legacy`, and `apply_transaction_result_legacy` pipeline were deleted.
- The current `commit` module remained the single retained transaction path.

The durable conclusion is that compatibility mirrors must be named as mirrors and must never look
like a second authoritative store. Duplicate write pipelines should be deleted once call-site and
behavior evidence proves them unused.

## Historical Evidence

Implementation commits:

- `5f8049d7a6` - quarantined retained canvas mirrors.
- `3148b91f71` - removed the legacy commit path.

Historical anchors were `ecosystem/fret-node/src/ui/canvas/widget.rs`,
`widget/widget_surface/construct.rs`, `widget/view_state/sync.rs`, the current `widget/commit/`
directory at that revision, and `ecosystem/fret-node/src/surface_policy_tests.rs`.

Recorded red/green and closeout validation:

- `retained_canvas_mirror_owner` first failed before the owner existed, then passed (1 test).
- `retained_canvas_commit_pipeline_has_no_legacy_mirror_writer retained_canvas_mirror_owner`
  passed (2 tests).
- `binding_surface_covers_instance_style_sync_and_history_helpers` passed (1 test).
- `cargo nextest run -p fret-node --no-default-features runtime` passed (46 tests).
- `cargo fmt --check`, compat and no-default package checks, and
  `python3 tools/check_layering.py` passed.

These tests and paths describe deleted retained code; the Git commits are the durable evidence.

## Supersession And Scope

Public retained constructor removal was explicitly outside this lane. Commit `575c57921d` performed
that compatibility exit. The canonical successor is
`docs/workstreams/fret-node-retained-exit-and-parity-seams-v1/CLOSEOUT_AUDIT_2026-05-28.md`.

Do not recreate the mirror owner or legacy feature as a compatibility shim. Any new public/runtime
state ownership question requires a new contract based on the current declarative surface.
