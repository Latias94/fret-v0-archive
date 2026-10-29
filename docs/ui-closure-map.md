---
title: UI Subsystem Closure Map
---

# UI Subsystem Closure Map

This page maps stable UI mechanism contracts to semantic owners, code, and behavior evidence.
ADRs remain normative. [Implementation alignment](./adr/IMPLEMENTATION_ALIGNMENT.md) records what
is usable now; plans and workstreams record migration progress. This page contains neither.

The ownership boundary is deliberate:

- `fret-runtime` owns Entity state, Resources, Extensions, handlers, owned work, and Window
  publication identity.
- `fret-ui` owns View/Element lowering and retained layout, input, focus, text, semantics, paint,
  and sealed replay mechanisms.
- `fret-ui-headless` owns pure interaction state; `fret-ui-primitives` owns neutral composition
  policy; recipe and domain crates own visual/product policy.
- `fret-render` owns backend-neutral frame and target contracts; concrete renderer and target hosts
  own GPU and platform details.

## Window Pipeline

```mermaid
flowchart LR
  HostIngress[Normalized host ingress] --> Runtime[Entity / Resource / Extension]
  Runtime --> Build[View / RenderOnce lowering]
  Build --> Layout[Layout]
  Layout --> Prepaint[Prepaint]
  Prepaint --> Paint[Paint and sealed replay products]
  Layout --> Input[Hit test / focus / capture]
  Layout --> Semantics[Semantics]
  Paint --> Publication[Atomic Window publication]
  Input --> Publication
  Semantics --> Publication
  Publication --> Frame[Backend-neutral frame]
  Frame --> Driver[Injected render driver]
  Driver --> Target[Host-owned target]
  Publication --> A11y[Host-neutral accessibility actions]
```

One publication generation must describe one coherent Window. A boundary-local cache or scene
fragment can prove only its own closure; it cannot claim complete Window ordering, input,
semantics, or renderer authority.

ADR [0345](./adr/0345-incremental-window-products-and-scene-execution.md) allows physical sharing beneath this complete logical publication.
The complete scene directory includes all non-boundary chrome and overlays; fragment reuse alone is not complete-frame authority.
Mutation-boundary proof and actual-host work counters must accompany the incremental implementation.

## Identity and Retention

| Identity or product | Owner and lifetime |
| --- | --- |
| `EntityId` | Runtime-owned mutable value identity; strong ownership is explicit. |
| Resource declaration and scoped slot | App, Workspace, or Window ambient/shared state; never a second Entity identity. |
| View placement / render attempt | One mounted occurrence and one candidate build; independent from Entity identity. |
| `WindowPublicationId` | One complete candidate or visible Window generation. |
| Element, node, view-boundary, cache, and scene-fragment IDs | Internal mechanism identities with narrower lifetimes; none can substitute for Entity or publication identity. |
| Boundary-local product | Sealed layout/prepaint/paint data whose completeness is proven for one boundary only. |
| Window-level product | Dispatch, focus/capture, active layers, final semantics, hit-test routing, command availability, and complete frame authority. |

Retained nodes, caches, publications, and renderer products store code-free kernel data and
generational IDs. Patch-domain callbacks, vtables, futures, typed values, and drop glue stay in
owner/epoch registries or frame-local carriers destroyed before a safe point. ADRs
[0336](./adr/0336-owned-runtime-code-and-code-free-retention.md),
[0342](./adr/0342-frame-local-advanced-elements-and-sealed-node-dispatch.md), and
[0344](./adr/0344-view-placements-and-atomic-window-publication.md) own this boundary.

## Cross-Mechanism Invariants

1. Logical pixels are the UI coordinate unit. Layout writes bounds; paint, hit testing, pointer
   coordinates, overlay anchors, and semantics consume those bounds.
2. Transform and clip stacks compose identically for paint, hit testing, event coordinates, visual
   bounds, and overlay placement.
3. Overlay roots and modal barriers constrain pointer routing, keyboard focus, command routing, and
   semantics reachability consistently.
4. Draw order is semantic input. A renderer may batch only when the ordered result is unchanged.
5. Resource release invalidates every retained product that references the released generation;
   replay fails closed instead of using stale GPU or text resources.
6. Hosts exchange normalized, code-free values with the runtime. They never receive a mutable
   application escape hatch or define UI interaction policy.
7. Every difficult UI behavior has a deterministic regression test or a stable diagnostic harness.

## Stable Mechanism Contracts

| Mechanism | Stable contract | Owner and code | Behavior evidence |
| --- | --- | --- | --- |
| View lowering and publication | Stateful `Entity<V: View>` and stateless `RenderOnce` share `IntoElement`; dependencies belong to placement attempts and complete products become visible atomically. ADRs [0334](./adr/0334-public-authoring-and-element-lowering-v2.md), [0344](./adr/0344-view-placements-and-atomic-window-publication.md). | `crates/fret-ui/src/view.rs`, `crates/fret-ui/src/publication.rs`, `crates/fret-runtime/src/window_publication/` | `crates/fret-ui/tests/view_authoring.rs`, `crates/fret-runtime/tests/view_publication.rs`, `crates/fret-ui/tests/window_ui_publication.rs` |
| Input dispatch and pointer capture | Dispatch phases are explicit. Replacing a capture target sends `PointerCancel` to the previous target. A pointer region may opt into capture-phase move observation without duplicate delivery. ADRs [0005](./adr/0005-retained-ui-tree.md), [0218](./adr/0218-input-dispatch-phases-prevent-default-and-action-availability-v2.md). | `crates/fret-ui/src/tree/dispatch/`, `crates/fret-ui/src/element.rs`, `crates/fret-ui/src/declarative/host_widget/event/pointer_region.rs` | `crates/fret-ui/src/tree/tests/pointer_move_layers.rs`, `crates/fret-ui/src/tree/tests/dispatch_phase.rs`, `crates/fret-ui/src/declarative/tests/interactions/pointer_regions.rs` |
| Focus, commands, and Window input state | Focus traversal respects scopes and barriers. Host consumers receive code-free Window input/arbitration snapshots; command availability remains authoritative over convenience booleans. ADRs [0020](./adr/0020-focus-and-command-routing.md), [0068](./adr/0068-focus-traversal-and-focus-scopes.md). | `crates/fret-ui/src/tree/ui_tree_focus.rs`, `crates/fret-ui/src/tree/commands.rs`, `crates/fret-runtime/src/window_input_context.rs` | `crates/fret-ui/src/tree/tests/focus_scope.rs`, `crates/fret-ui/src/tree/tests/window_input_arbitration_snapshot.rs`, `crates/fret-ui/src/tree/tests/window_command_action_availability_snapshot.rs` |
| Layers, overlays, and outside press | Overlays are ordered roots. Modal barriers block underlay interaction; non-modal outside press can observe without stealing the target event. Policy such as dismiss reasons and focus restore stays outside `fret-ui`. ADRs [0011](./adr/0011-overlays-and-multi-root.md), [0067](./adr/0067-overlay-policy-architecture-dismissal-focus-portal.md), [0069](./adr/0069-outside-press-and-dismissable-non-modal-overlays.md). | `crates/fret-ui/src/tree/layers/`, `crates/fret-ui/src/tree/ui_tree_outside_press.rs` | `crates/fret-ui/src/tree/tests/outside_press.rs`, `crates/fret-ui/src/tree/tests/pointer_occlusion.rs`, `crates/fret-ui/src/tree/tests/focus_barrier_routing_harness.rs` |
| Layout and geometry | Constraint and Flex/Grid semantics are portable; layout-engine choice is internal. Render transforms affect paint, hit testing, pointer coordinates, and visual-bound queries. ADRs [0035](./adr/0035-layout-constraints-and-optional-taffy-integration.md), [0057](./adr/0057-declarative-layout-style-and-flex-semantics.md), [0082](./adr/0082-render-transform-hit-testing.md). | `crates/fret-ui/src/declarative.rs`, `crates/fret-ui/src/tree/layout/`, `crates/fret-ui/src/tree/hit_test.rs` | `crates/fret-ui/src/tree/tests/transforms.rs`, `crates/fret-ui/src/tree/tests/bounds_tree.rs`, `crates/fret-ui/src/tree/tests/measure_in.rs` |
| Anchored placement | Anchor geometry is Window-logical and transform-aware; flip, clamp, and sizing are deterministic mechanism vocabulary, not component policy. ADR [0064](./adr/0064-overlay-placement-contract.md). | `crates/fret-ui/src/overlay_placement/` | `crates/fret-ui/src/overlay_placement/tests.rs` |
| Scrolling and virtualization | Scroll state and viewport math are mechanisms. Row construction belongs to View rendering; retained window products and keep-alive state are code-free and placement-owned. ADRs [0042](./adr/0042-virtualization-and-large-lists.md), [0070](./adr/0070-virtualization-contract.md), [0343](./adr/0343-placement-owned-virtual-list-windowing.md). | `crates/fret-ui/src/scroll/`, `crates/fret-ui/src/virtual_list/`, `crates/fret-ui/src/tree/prepaint/virtual_list.rs` | `crates/fret-ui/src/declarative/tests/virtual_list/`, `crates/fret-ui/src/tree/tests/scroll_into_view.rs` |
| Text and IME | Selection, caret, composition, hit testing, and geometry use explicit text contracts. Query and edit authority remain separate, and cache reuse preserves interaction-visible geometry. ADRs [0012](./adr/0012-keyboard-ime-and-text-input.md), [0044](./adr/0044-text-editing-state-and-commands.md), [0045](./adr/0045-text-geometry-queries-hit-testing-and-caret-metrics.md), [0071](./adr/0071-text-input-multiline-composition-contract.md). | `crates/fret-ui/src/text/input/`, `crates/fret-ui/src/text/area/`, `crates/fret-ui/src/elements/runtime.rs` | `crates/fret-ui/src/text/input/tests.rs`, `crates/fret-ui/src/text/area/tests.rs`, `crates/fret-ui/src/declarative/tests/view_cache.rs` |
| Semantics and accessibility | Snapshot coordinates include Window, tree, revision, and target. Actions validate reachability, advertised capability, payload, owner, and epoch before mutation; host adapters cannot retarget failures. ADRs [0033](./adr/0033-semantics-tree-and-accessibility-bridge.md), [0340](./adr/0340-host-neutral-accessibility-action-ingress.md). | `crates/fret-ui/src/tree/ui_tree_semantics.rs`, `crates/fret-ui/src/tree/ui_tree_accessibility.rs`, `crates/fret-a11y-accesskit/src/` | `crates/fret-ui/tests/accessibility_action_convergence.rs`, `crates/fret-ui/src/tree/tests/accessibility_actions.rs` |
| Paint, clips, and replay | Scene state is explicit and ordered. Rounded clips and affine transforms use the same local evaluation spaces in UI and renderer. A replay product is reusable only while its exact resource closure remains resident. ADRs [0019](./adr/0019-scene-state-stack-and-layers.md), [0055](./adr/0055-frame-recording-and-subtree-replay-caching.md), [0078](./adr/0078-scene-transform-and-clip-composition.md). | `crates/fret-ui/src/paint.rs`, `crates/fret-ui/src/tree/paint/`, `crates/fret-ui/src/tree/view_boundary.rs` | `crates/fret-ui/src/tree/tests/paint_cache.rs`, `crates/fret-ui/src/tree/tests/view_cache.rs`, `crates/fret-render-wgpu/tests/affine_clip_conformance.rs` |
| Foreground and theme cascade | Inherited foreground is paint state, not a wrapper layout node. Explicit element color wins; opt-in text/icons may use the inherited value. Theme keys remain typed. ADRs [0032](./adr/0032-style-tokens-and-theme-resolution.md), [0050](./adr/0050-theme-config-schema-and-baseline-tokens.md), [0066](./adr/0066-fret-ui-runtime-contract-surface.md). | `crates/fret-ui/src/element.rs`, `crates/fret-ui/src/declarative/mount.rs`, `crates/fret-ui/src/theme/`, `ecosystem/fret-ui-kit/src/declarative/current_color.rs` | `ecosystem/fret-ui-kit/src/declarative/current_color.rs`, `ecosystem/fret-ui-kit/src/declarative/text.rs` |
| Scheduling and owned work | Redraw is event-driven; continuous frames require an explicit lease. Tasks, Subscriptions, timers, effects, and completions remain cancellable, owner/epoch-attributed, and stale-result-safe. ADRs [0001](./adr/0001-app-effects.md), [0034](./adr/0034-timers-animation-and-redraw-scheduling.md), [0184](./adr/0184-execution-and-concurrency-surface-v1.md). | `crates/fret-runtime/src/effect.rs`, `crates/fret-runtime/src/task.rs`, `crates/fret-runtime/src/subscription/` | `crates/fret-runtime/tests/task_lifecycle.rs`, `crates/fret-runtime/tests/stale_completion.rs`, `crates/fret-ui/src/tree/tests/timer_dispatch.rs` |
| Renderer and target handoff | UI emits backend-neutral ordered scene/frame data. The concrete renderer owns GPU resources and presentation; target replacement waits for exact release acknowledgement. ADRs [0009](./adr/0009-renderer-ordering-and-batching.md), [0010](./adr/0010-wgpu-context-ownership.md), [0338](./adr/0338-vnext-crate-topology-and-host-boundaries.md). | `crates/fret-render/src/`, `crates/fret-render-wgpu/src/renderer/`, `crates/fret-host-winit/src/lib.rs`, `crates/fret-host-web/src/lib.rs` | `crates/fret-render-wgpu/tests/`, `tools/check_vnext_topology.py` |
| Docking and embedded viewports | The dock graph is portable data. Tear-out, cross-window drag, overlays, and viewport capture share explicit arbitration; policy remains in `fret-docking`. ADRs [0013](./adr/0013-docking-ops-and-persistence.md), [0025](./adr/0025-viewport-input-forwarding.md), [0072](./adr/0072-docking-interaction-arbitration-matrix.md). | `crates/fret-core/src/dock/`, `ecosystem/fret-docking/src/dock/`, `ecosystem/fret-docking/src/runtime/` | `ecosystem/fret-docking/src/dock/tests/`, `apps/fret-examples/src/docking_arbitration_demo.rs` |

## Closure Rule

A mechanism is closed only when:

1. its owning ADR is accepted and no competing owner exists;
2. mechanism and policy dependencies follow the package boundary;
3. production code and focused behavior evidence agree;
4. retained products have explicit identity, lifetime, invalidation, and resource closure;
5. difficult failures are diagnosable without a source-parser assertion standing in for runtime
   correctness.

Use [golden architecture](./golden-architecture.md) for a repository-wide navigation table and
[reference stack](./reference-stack-ui-behavior.md) for non-normative APG, Radix, Floating UI, and
other behavior sources.
