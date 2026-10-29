# Fret Architecture

Fret is a GPU-first Rust UI framework for desktop productivity software and editor-grade workbenches.
It owns multi-window, docking, text, input, accessibility, and layered-rendering infrastructure.
It does not own an editor product's assets, scene model, tools, history, indexing, or build pipeline.

This page defines the target concepts, owner graph, and system invariants. Accepted decisions and
their alternatives live in [ADRs](./adr/README.md); implementation status lives only in
[implementation alignment](./adr/IMPLEMENTATION_ALIGNMENT.md); delivery order lives in the active
plan and workstream. Do not copy progress, repository inventories, or gate output into this page.

## Target Scope

The vNext architecture will provide:

- a portable runtime for state, scoped services, extensions, commands, and owned work;
- a declarative UI authoring path over retained layout, input, focus, text, semantics, and paint;
- backend-neutral rendering, target-lifetime contracts, and native/browser hosts;
- headless interaction state, neutral primitives, and focused component recipes;
- multi-window docking and embedded viewport contracts.

Fret deliberately does not promise source compatibility with the 0.1 authoring generation. The
first coherent vNext release is gated by [STRATEGY.md](../STRATEGY.md), not by package presence in
the current checkout.

## Owner Graph

```mermaid
flowchart TB
  App[Application using fret] --> Facade[fret composition]
  Facade --> Runtime[fret-runtime]
  Facade --> UI[fret-ui]
  Facade --> Host[Target host]
  Facade --> RenderWgpu[fret-render-wgpu]
  Facade --> Recipes[Recipe and domain crates]
  Recipes --> Primitives[fret-ui-primitives]
  Primitives --> Headless[fret-ui-headless]
  Recipes --> UI
  Primitives --> UI
  UI --> Runtime
  UI --> Core[fret-core]
  UI --> RenderContract
  Runtime --> Core
  Host --> Platform[fret-platform]
  Host --> UI
  Host --> Runtime
  Host --> RenderContract[fret-render]
  RenderWgpu --> RenderContract
  RenderWgpu --> Core
```

Dependency arrows mean "uses". Target hosts retain the OS Window or browser Canvas and inject a
renderer through `fret-render`; they do not expose target handles or concrete GPU APIs to
`fret-runtime` or `fret-ui`.

## Core Model

### Authoring and identity

Ordinary application control flow uses twelve nouns:

`Entity`, `View`, `ViewCx`, `UpdateCx`, `RenderOnce`, `ComponentCx`, `IntoElement`, `Resource`,
`Extension`, `ExtensionPoint`, `Task`, and `Subscription`.

- `Entity<T>` is the sole independently allocated mutable value identity.
- `Entity<V: View>` supplies stateful UI; `RenderOnce` supplies stateless UI.
- Both lower through one `IntoElement` child contract.
- `EntityId`, mounted View placement identity, render-attempt identity, Window publication
  identity, and internal element/node/boundary identities remain distinct.
- Rendering observes state immutably. Successful `UpdateCx` mutation advances revision and drives
  invalidation; authors do not maintain a parallel notification doctrine.

ADR [0334](./adr/0334-public-authoring-and-element-lowering-v2.md) owns authoring; ADR
[0344](./adr/0344-view-placements-and-atomic-window-publication.md) owns placement/publication.

### Shared state, extension, and work

- `Resource` is scoped ambient or shared state, resolved through Window, Workspace, and App scopes.
  It is not a second Entity model.
- `Extension` stages an inert, attributable contribution graph and makes it visible only after
  validation. Closing an Extension quiesces its handlers and work before replacement.
- `Task`, `Subscription`, handlers, timers, effects, and completions carry owner and code-epoch
  provenance. Stale ingress fails closed.
- Query services are Resources; query entries are Entities with explicit observers and bounded
  cache ownership.

ADRs [0335](./adr/0335-scoped-resources-and-transactional-extensions.md),
[0336](./adr/0336-owned-runtime-code-and-code-free-retention.md), and
[0339](./adr/0339-query-resource-ownership-and-cache-lifecycles.md) own these contracts.

### Window publication and code lifetime

Each Window exposes one current publication. A replacement is prepared detached, validated, and made
visible by one head swap. ADR 0345 permits unchanged immutable code-free blocks to be shared; logical completeness does not require a full physical remount. Tree, semantics, accessibility bindings, focus, input, caches,
virtualization, query observers, and interaction products must agree on that publication.

Retained products contain sealed kernel data and generational IDs only. Patch-domain callbacks,
typed values, vtables, futures, and drop glue remain in owner/epoch registries or frame-local
carriers that are destroyed before a live-code safe point. Capability-scoped handler contexts are
synchronous, non-extensible authority values; there is no mutable application host object.

ADRs [0336](./adr/0336-owned-runtime-code-and-code-free-retention.md),
[0337](./adr/0337-transactional-live-code-patching.md),
[0341](./adr/0341-capability-scoped-ui-handler-contexts.md),
[0342](./adr/0342-frame-local-advanced-elements-and-sealed-node-dispatch.md), and
[0344](./adr/0344-view-placements-and-atomic-window-publication.md) own this lifecycle.

### UI, rendering, and hosts

The UI pipeline is declarative authoring over retained mechanisms:

```text
View / RenderOnce -> element lowering -> layout -> prepaint -> paint + semantics
                  -> atomic Window product -> backend-neutral frame -> render driver -> target
```

`fret-ui` owns layout, routing, focus, capture, text, semantics, paint emission, and sealed replay
products. `fret-render` owns backend-neutral frame, resource, target-lease, result, and
acknowledgement contracts. `fret-render-wgpu` exclusively owns concrete GPU state, surfaces,
uploads, pipelines, submission, and presentation. Native and web hosts own event loops and target
lifetime; target replacement waits for exact renderer release acknowledgement.

Accessibility semantics and action validation are UI-owned. Native AccessKit and browser DOM/ARIA
adapters translate host requests into the same host-neutral request contract defined by ADR
[0340](./adr/0340-host-neutral-accessibility-action-ingress.md).

ADR [0338](./adr/0338-vnext-crate-topology-and-host-boundaries.md) owns package and host boundaries.

### Incremental execution and cost

ADR [0345](./adr/0345-incremental-window-products-and-scene-execution.md) defines reusable Window products and one complete ordered scene input.
Sealed construction and audited mutations maintain retention proof; removing repeated full-phase checks requires equivalent safety evidence.
The host distinguishes invalidation from presentation and never selects a flat/chunk caching policy.
The renderer consumes compact primitive batches plus required local effect passes; conservative dependency-preserving reordering follows amended ADR 0009.
CPU fragment reuse, flat assembly, and whole-stream uploads are measured strategies, not separate authoring contracts.
Persistent GPU geometry and a general render DAG are optional optimizations requiring evidence.

In-process patch machinery is deferred beyond V1 under ADR 0337.
Ordinary owner/epoch safety, exact Extension departure, supervised restart, and browser full reload remain mandatory.

### Mechanism and policy

`fret-ui` is mechanism-only. It may expose generic layers, focus/capture, geometry, placement,
layout, scrolling, virtualization, text, semantics, and paint contracts. Headless state belongs in
`fret-ui-headless`; design-system-neutral interaction policy belongs in `fret-ui-primitives`;
visual and domain policy belongs in recipe crates such as `fret-ui-shadcn` and `fret-docking`.

## System Invariants

1. Every hard responsibility has one owner; facade crates compose owners but do not reimplement
   them.
2. Public state has one identity doctrine (`Entity`) and shared ambient state has one scoped
   doctrine (`Resource`).
3. Stateful and stateless UI share one element-lowering path.
4. Retained Window, cache, and renderer products are code-free; executable code is owner/epoch
   classified.
5. A Window generation becomes visible atomically or not at all; retirement and shutdown are
   deterministic and descendants-first.
6. Layout writes bounds. Paint, hit testing, pointer coordinates, overlay anchors, and semantics
   interpret the same logical coordinate spaces and transform/clip stacks.
7. Overlay roots and modal barriers constrain input, focus, hit testing, and semantics consistently.
8. Target hosts normalize ingress and own target lifetime, but cannot choose runtime policy or
   reach mutable application state through a catch-all context.
9. Concrete GPU APIs do not cross `fret-render`; UI code uses stable scene/resource identities.
10. Compatibility and diagnostic paths are explicit and cannot count as evidence for their
    replacements.

## Contract Ownership

| Contract | Owner |
| --- | --- |
| Public authoring and lowering | ADR 0334 |
| Scoped Resources and transactional Extensions | ADR 0335 |
| Code ownership and code-free retention | ADR 0336 |
| Native live-code transaction and restart boundary | ADR 0337 |
| Crate topology, renderer boundary, hosts, and composition | ADR 0338 |
| Query ownership and cache lifecycle | ADR 0339 |
| Accessibility action ingress | ADR 0340 |
| Capability-scoped handler contexts | ADR 0341 |
| Frame-local advanced Elements and sealed dispatch | ADR 0342 |
| Incremental Window products and scene execution | ADR 0345 |
| Placement-owned virtual-list windowing | ADR 0343 |
| View placements and atomic Window publication | ADR 0344 |

Alternatives, consequences, and required evidence remain in those ADRs. Product success measures
and release stop lines remain in [STRATEGY.md](../STRATEGY.md).

## Navigate

- [Golden architecture](./golden-architecture.md): crate/module to ADR, code, and gate.
- [UI closure map](./ui-closure-map.md): stable UI mechanisms and behavioral evidence.
- [Crate boundary guide](./crate-usage-guide.md) and [dependency policy](./dependency-policy.md):
  package ownership and enforceable layering rules.
- [Repository references](./repo-ref.md): pinned, non-normative upstream sources.
