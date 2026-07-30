# Fret Node Event Runtime Adapter v1 - Closeout Audit

Date: 2026-05-25
Status: Historical (closed and superseded)

## Verdict

This lane isolated retained event-route preparation behind a named adapter without widening into
pointer, keyboard, command, layout, semantics, or paint policy. It closed successfully on
2026-05-25. The retained implementation was intentionally deleted three days later when
`compat-retained-canvas` was removed; it is not a current authoring or runtime entrypoint.

## Shipped Contract

- `CanvasEventRuntimeCx` and `dispatch_canvas_event` owned runtime-theme sync, view-state sync,
  last-bounds update, and dispatch into the existing event router.
- The retained `EventCx` binding forwarded through that contract instead of owning route
  preparation directly.
- Source-policy coverage kept the adapter and top-level router free of retained `EventCx`,
  `CommandCx`, `LayoutCx`, `PaintCx`, `PrepaintCx`, bridge, and compatibility-facade terms.
- The final retained-edge audit found no additional event-runtime edge that could be removed
  without crossing into a different behavior family. Remaining retained `EventCx` impls were
  policy bindings, not route-preparation owners.

The durable architectural conclusion is that lifecycle bindings may adapt into a narrow route
contract, but must not become the owner of route preparation or unrelated interaction policy.

## Historical Evidence

The implementation is recoverable from Git:

- `d9176aeb54` - introduced the adapter seam.
- `ad099786e5` - recorded the retained-edge audit.
- `d6c932a59f` - closed the lane.
- Historical code paths:
  - `ecosystem/fret-node/src/ui/canvas/widget/event_runtime_adapter.rs`
  - `ecosystem/fret-node/src/ui/canvas/widget/retained_widget_runtime_event.rs`
  - `ecosystem/fret-node/src/ui/canvas/widget/event_router.rs`
  - `ecosystem/fret-node/src/ui/canvas/widget/event_router_cx.rs`

Recorded closeout validation:

- `cargo fmt --check --package fret-node` passed.
- `cargo test -p fret-node --features compat-retained-canvas event_runtime_adapter` passed.
- Default and `compat-retained-canvas` `cargo check -p fret-node` passed.
- `python3 tools/check_layering.py` and `git diff --check` passed.

These results describe the historical retained implementation; the named test and feature were
removed with that implementation.

## Supersession And Scope

Commit `575c57921d` removed the retained canvas compatibility island. The supported codebase must
not recreate this adapter merely to preserve the old shape. See the canonical successor closeout:
`docs/workstreams/fret-node-retained-exit-and-parity-seams-v1/CLOSEOUT_AUDIT_2026-05-28.md`.

Any future route-policy redesign, command dispatch, paint/prepaint, layout, or semantics work needs
a new narrowly owned lane.
