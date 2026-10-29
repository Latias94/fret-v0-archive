# Fret Golden Architecture

This is the repository navigation layer. It maps each architectural owner or stable mechanism to
its contract, code entry point, and strongest focused gate. It does not describe implementation
progress. Read [implementation alignment](./adr/IMPLEMENTATION_ALIGNMENT.md) for status and the
active workstream for execution evidence.

Use the narrowest row that owns your change. An architectural slice is closed only when its ADR,
implementation, behavior evidence, observability, and dependency boundary agree.

## vNext Contract Owners

| Area | Semantic owner | ADR | Code entry | Focused gate or evidence |
| --- | --- | --- | --- | --- |
| Public authoring and lowering | `fret-runtime`, `fret-ui`, `fret` | [0334](./adr/0334-public-authoring-and-element-lowering-v2.md) | `crates/fret-runtime/src/entity.rs`, `crates/fret-ui/src/view.rs`, `ecosystem/fret/src/lib.rs` | `tools/test_vnext_authoring.py`, `tools/test_vnext_facade_authoring.py` |
| Resources and Extensions | `fret-runtime` | [0335](./adr/0335-scoped-resources-and-transactional-extensions.md) | `crates/fret-runtime/src/resource/`, `crates/fret-runtime/src/extension/` | `crates/fret-runtime/tests/resource_scopes.rs`, `crates/fret-runtime/tests/extension_transactions.rs` |
| Owner/epoch lifecycle and retention | `fret-runtime`, `fret-ui` | [0336](./adr/0336-owned-runtime-code-and-code-free-retention.md) | `crates/fret-runtime/src/owner.rs`, `crates/fret-runtime/src/code_epoch.rs`, `crates/fret-ui/src/elements/runtime/kernel_state.rs` | `crates/fret-runtime/tests/code_epoch_ownership.rs`, `crates/fret-runtime/tests/task_lifecycle.rs` |
| Deferred in-process live-code transaction | `fret-runtime`, `fretboard`, injected adapter | [0337](./adr/0337-transactional-live-code-patching.md) | `crates/fret-runtime/src/code_epoch.rs`, `tools/vnext_live_code_latency/` | `tools/test_vnext_live_code_protocol.py`, `tools/test_vnext_live_code_runner.py` |
| Package, renderer, host, and facade topology | owning crates selected by `fret` | [0338](./adr/0338-vnext-crate-topology-and-host-boundaries.md) | `crates/fret-render/src/lib.rs`, `crates/fret-render-wgpu/src/lib.rs`, `crates/fret-host-winit/src/lib.rs`, `crates/fret-host-web/src/lib.rs` | `tools/check_vnext_topology.py`, `tools/check_layering.py` |
| Query ownership and cache lifecycle | Resource-scoped Query service plus Entity entries | [0339](./adr/0339-query-resource-ownership-and-cache-lifecycles.md) | `ecosystem/fret-query/src/lib.rs` | Legacy behavior evidence only: `cargo nextest run -p fret-query`; vNext is not implemented |
| Accessibility action ingress | `fret-core`, `fret-ui`, host adapters | [0340](./adr/0340-host-neutral-accessibility-action-ingress.md) | `crates/fret-core/src/semantics/action_ingress.rs`, `crates/fret-ui/src/tree/ui_tree_accessibility.rs` | `crates/fret-ui/tests/accessibility_action_convergence.rs` |
| Capability-scoped UI handlers | `fret-runtime` registry plus `fret-ui` contexts | [0341](./adr/0341-capability-scoped-ui-handler-contexts.md) | `crates/fret-runtime/src/handler.rs`, `crates/fret-ui/src/action.rs` | `crates/fret-ui/tests/view_listener_publication.rs`, `crates/fret-runtime/tests/window_handler_publication.rs` |
| Frame-local advanced Elements | `fret-ui` frame and sealed kernel state | [0342](./adr/0342-frame-local-advanced-elements-and-sealed-node-dispatch.md) | `crates/fret-ui/src/elements/runtime.rs`, `crates/fret-ui/src/tree/view_boundary.rs` | `crates/fret-ui/src/tree/tests/view_cache.rs`, `crates/fret-ui/src/declarative/tests/element_state_lifecycle.rs` |
| Virtual-list windowing | View placement plus code-free virtualizer state | [0343](./adr/0343-placement-owned-virtual-list-windowing.md) | `crates/fret-ui/src/virtual_list/`, `crates/fret-ui/src/tree/prepaint/virtual_list.rs` | `crates/fret-ui/src/declarative/tests/virtual_list/` |
| Atomic Window publication | `fret-runtime` head plus `fret-ui` products | [0344](./adr/0344-view-placements-and-atomic-window-publication.md) | `crates/fret-runtime/src/window_publication/`, `crates/fret-ui/src/publication.rs` | `crates/fret-runtime/tests/view_publication.rs`, `crates/fret-ui/tests/window_ui_publication.rs` |
| Incremental Window and scene execution | UI product owner plus renderer | [0345](./adr/0345-incremental-window-products-and-scene-execution.md) | `crates/fret-ui/src/publication.rs`, `crates/fret-render-wgpu/src/renderer/` | Planned U26-U29 actual-host work/cost gates; [source reassessment](./audits/rendering-architecture-reassessment-2026-10.md), not implementation proof |

## Stable Mechanism Map

These mechanisms remain constraints unless an active ADR explicitly changes their observable
behavior. Package movement does not authorize behavior drift.

| Mechanism | Contract | Primary code | Behavior evidence |
| --- | --- | --- | --- |
| Portable identities, geometry, input, scene, and semantics | [0002](./adr/0002-display-list.md), [0004](./adr/0004-resource-handles.md), [0017](./adr/0017-multi-window-display-and-dpi.md) | `crates/fret-core/src/ids.rs`, `crates/fret-core/src/geometry.rs`, `crates/fret-core/src/input/`, `crates/fret-core/src/scene/`, `crates/fret-core/src/semantics.rs` | `crates/fret-core/tests/scene_state_stack_conformance.rs`, `crates/fret-core/tests/semantics_action_values.rs` |
| Effects, scheduling, commands, and key context | [0001](./adr/0001-app-effects.md), [0020](./adr/0020-focus-and-command-routing.md), [0034](./adr/0034-timers-animation-and-redraw-scheduling.md) | `crates/fret-runtime/src/effect.rs`, `crates/fret-ui/src/tree/commands.rs`, `crates/fret-ui/src/tree/shortcuts.rs` | `crates/fret-runtime/tests/task_lifecycle.rs`, `crates/fret-ui/src/tree/tests/window_command_action_availability_snapshot.rs` |
| Input routing, capture, focus, and barriers | [0005](./adr/0005-retained-ui-tree.md), [0068](./adr/0068-focus-traversal-and-focus-scopes.md), [0218](./adr/0218-input-dispatch-phases-prevent-default-and-action-availability-v2.md) | `crates/fret-ui/src/tree/dispatch/`, `crates/fret-ui/src/tree/ui_tree_focus.rs`, `crates/fret-ui/src/tree/layers/` | `crates/fret-ui/src/tree/tests/pointer_move_layers.rs`, `crates/fret-ui/src/tree/tests/focus_scope.rs` |
| Multi-root overlays and outside press | [0011](./adr/0011-overlays-and-multi-root.md), [0067](./adr/0067-overlay-policy-architecture-dismissal-focus-portal.md), [0069](./adr/0069-outside-press-and-dismissable-non-modal-overlays.md) | `crates/fret-ui/src/tree/layers/`, `crates/fret-ui/src/tree/ui_tree_outside_press.rs` | `crates/fret-ui/src/tree/tests/outside_press.rs`, `crates/fret-ui/src/tree/tests/pointer_occlusion.rs` |
| Layout and transform-aware geometry | [0035](./adr/0035-layout-constraints-and-optional-taffy-integration.md), [0057](./adr/0057-declarative-layout-style-and-flex-semantics.md), [0082](./adr/0082-render-transform-hit-testing.md) | `crates/fret-ui/src/declarative.rs`, `crates/fret-ui/src/tree/layout/`, `crates/fret-ui/src/tree/hit_test.rs` | `crates/fret-ui/src/tree/tests/transforms.rs`, `crates/fret-ui/src/tree/tests/bounds_tree.rs` |
| Anchored placement | [0064](./adr/0064-overlay-placement-contract.md) | `crates/fret-ui/src/overlay_placement/` | `crates/fret-ui/src/overlay_placement/tests.rs` |
| Scrolling and virtualization | [0042](./adr/0042-virtualization-and-large-lists.md), [0047](./adr/0047-virtual-list-data-source-and-stable-item-keys.md), [0070](./adr/0070-virtualization-contract.md) | `crates/fret-ui/src/scroll/`, `crates/fret-ui/src/virtual_list/` | `crates/fret-ui/src/declarative/tests/virtual_list/`, `crates/fret-ui/src/tree/tests/scroll_into_view.rs` |
| Text editing, IME, selection, and geometry | [0012](./adr/0012-keyboard-ime-and-text-input.md), [0044](./adr/0044-text-editing-state-and-commands.md), [0045](./adr/0045-text-geometry-queries-hit-testing-and-caret-metrics.md), [0071](./adr/0071-text-input-multiline-composition-contract.md) | `crates/fret-ui/src/text/input/`, `crates/fret-ui/src/text/area/` | `crates/fret-ui/src/text/input/tests.rs`, `crates/fret-ui/src/text/area/tests.rs` |
| Semantics production and accessibility bridge | [0033](./adr/0033-semantics-tree-and-accessibility-bridge.md), [0073](./adr/0073-active-descendant-and-composite-widget-semantics.md), [0340](./adr/0340-host-neutral-accessibility-action-ingress.md) | `crates/fret-ui/src/tree/ui_tree_semantics.rs`, `crates/fret-a11y-accesskit/src/` | `crates/fret-ui/tests/accessibility_action_convergence.rs`, `crates/fret-a11y-accesskit/src/tests.rs` |
| Paint, clips, transforms, and replay caching | [0019](./adr/0019-scene-state-stack-and-layers.md), [0055](./adr/0055-frame-recording-and-subtree-replay-caching.md), [0078](./adr/0078-scene-transform-and-clip-composition.md) | `crates/fret-ui/src/paint.rs`, `crates/fret-ui/src/tree/paint/`, `crates/fret-ui/src/tree/paint_cache.rs` | `crates/fret-ui/src/tree/tests/paint_cache.rs`, `crates/fret-render-wgpu/tests/affine_clip_conformance.rs` |
| Renderer ordering, resource closure, and presentation | [0009](./adr/0009-renderer-ordering-and-batching.md), [0010](./adr/0010-wgpu-context-ownership.md), [0015](./adr/0015-frame-lifecycle-and-submission-order.md) | `crates/fret-render/src/`, `crates/fret-render-wgpu/src/renderer/` | `crates/fret-render-wgpu/tests/`, `crates/fret-render-wgpu/src/renderer/tests.rs` |
| Dock graph, tear-out, and viewport arbitration | [0013](./adr/0013-docking-ops-and-persistence.md), [0025](./adr/0025-viewport-input-forwarding.md), [0072](./adr/0072-docking-interaction-arbitration-matrix.md) | `crates/fret-core/src/dock/`, `ecosystem/fret-docking/src/dock/`, `ecosystem/fret-docking/src/runtime/` | `ecosystem/fret-docking/src/dock/tests/`, `apps/fret-examples/src/docking_arbitration_demo.rs` |
| Diagnostics and scripted interaction evidence | [0036](./adr/0036-observability-tracing-and-ui-inspector-hooks.md), [0159](./adr/0159-ui-diagnostics-snapshot-and-scripted-interaction-tests.md) | `crates/fret-ui/src/tree/debug/`, `crates/fret-render-wgpu/src/renderer/diagnostics.rs` | `tools/diag_gate_interaction_kernel_v1.py`, `tools/diag-scripts/` |

## Boundary Checks

Run focused tests for the row you changed, then enforce cross-crate ownership with:

```bash
python3 tools/check_layering.py
python3 tools/check_vnext_topology.py
python3 tools/test_vnext_authoring.py
```

Rust semantics belong to rustc and Rust tests. Repository scripts may validate Cargo metadata,
deterministic artifacts, document structure, or an exact temporary migration inventory; they must
not reconstruct Rust name resolution, receiver types, call graphs, Drop behavior, ABI provenance,
or safety from source text. A green script reports only the fact it directly observed. Cold-author
and GPUI comparisons are human/external evaluation inputs, not automated source-analysis gates;
the repository keeps only real downstream compiler/runtime fixtures. Live-code measurement-tool tests remain
research evidence in the manual, scheduled, or research-path-scoped
`vnext-research-evidence.yml` workflow rather than ordinary PR or release gates.

Use [the UI closure map](./ui-closure-map.md) when a change crosses multiple UI mechanisms. Use
[the ADR index](./adr/README.md) to amend a hard contract rather than adding a second owner.
