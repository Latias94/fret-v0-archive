# Fret Node Retained Exit And Parity Seams v1 - Closeout Audit

Date: 2026-05-28
Status: Historical (closed)

## Verdict

This lane completed four scoped refactors and closed the retained canvas compatibility era:

1. deleted `compat-retained-canvas` and its retained source, transport, and policy-test island;
2. replaced public retained `NodeGraphCanvas` guidance with binding/controller/declarative
   composition;
3. moved generic two-dimensional resize-handle vocabulary into `fret-canvas`;
4. made `disable_keyboard_a11y` gate the declarative active-descendant path.

It intentionally did not build the final accessibility model or a broad ReactFlow hook facade.

## Shipped State

- Supported node-graph authoring uses `NodeGraphSurfaceBinding`, `node_graph_surface(...)`,
  `NodeGraphController`, stores/callbacks, and declarative paint-only internals.
- Generic `ResizeHandle2D` and `ResizeHandleSet2D` live in `fret_canvas::interaction`; `fret-node`
  keeps graph-named aliases at its boundary.
- `NodeGraphInteractionState.disable_keyboard_a11y` suppresses declarative active-descendant/a11y
  internals at `sync_binding_internals_for_surface`.
- Focused conformance covers both disabled behavior and the default focused-port
  active-descendant path.
- Store-level callbacks and middleware remain the extension surface. Deleted retained UI contexts
  are not an extension point to recreate.

## Durable Evidence Anchors

- Exit implementation: commit `575c57921d`.
- Retained feature/source absence guard:
  `ecosystem/fret-node/src/surface_policy_tests.rs`.
- Generic mechanism:
  `ecosystem/fret-canvas/src/interaction/resize.rs` and
  `ecosystem/fret-canvas/src/interaction/mod.rs`.
- Graph aliases:
  `ecosystem/fret-node/src/ui/canvas/resize_handle.rs` and
  `ecosystem/fret-node/src/ui/presenter.rs`.
- A11y behavior:
  `ecosystem/fret-node/src/ui/declarative/paint_only/surface_frame.rs`.
- Conformance tests:
  `ecosystem/fret-node/src/ui/declarative/paint_only/tests.rs`, including
  `node_graph_surface_disable_keyboard_a11y_suppresses_active_descendant` and
  `node_graph_surface_active_descendant_points_to_focused_port_semantics_node`.
- Contract and parity record:
  `docs/adr/0330-retained-runtime-internal-and-compat-surface.md` and
  `docs/node-graph-xyflow-parity.md`.

## Recorded Closeout Validation

On 2026-05-28:

- `cargo fmt --check` passed.
- `cargo nextest run -p fret-node --no-default-features` passed (131 tests).
- `cargo nextest run -p fret-node` passed (444 tests).
- `cargo nextest run -p fret-canvas` passed (72 tests).
- `cargo clippy -p fret-node --no-default-features --all-targets -- -D warnings` passed.
- `cargo clippy -p fret-canvas --all-targets -- -D warnings` passed.
- `python3 tools/check_layering.py` and `git diff --check` passed.
- The focused resize-handle and active-descendant tests passed.

These are closeout-time results, not a claim about today's workspace test counts.

## Residual Boundary

The lane deferred full semantic focus nodes for nodes, edges, and ports; port-focus authoring;
minimap and controls focus; and a broader ReactFlow hook or declarative UI interception facade.
Those need new contracts and a new narrow lane. This historical workstream must not be reopened,
and retained widget contexts must not return as a shortcut.
