# Node Graph Subsystem Status

`fret-node` contains valuable editor-grade graph mechanisms, but its checked-in application
integration belongs to the frozen 0.1 generation. There is no supported vNext node-editor
authoring path yet. This page records the subsystem boundary and migration target; it deliberately
contains no copyable application example.

## Durable Model

The subsystem separates three concerns:

1. a serializable graph document and deterministic transactions;
2. headless editor state, geometry, indexes, routing, history, and change application;
3. UI projection, interaction, overlays, and domain-specific render policy.

That separation is worth preserving. The existing binding, controller, projection-model, and
declarative-surface APIs are migration inputs, not a second public Fret programming model.

## vNext Ownership Target

- The authoritative graph document and independently mutable view state use `Entity` identity.
- A stateful editor surface is an `Entity<V: View>`; stateless graph chrome uses `RenderOnce` and
  lowers through `IntoElement`.
- Shared routing, persistence, collaboration, or indexing services are scoped `Resource` values.
- Feature-owned node types, edge types, commands, and panels are contributed by transactional
  `Extension` installs with stable IDs.
- Event products retain handler IDs and sealed metadata. Invocation validates owner, code epoch,
  current window publication, placement membership, and handler kind before constructing a narrow
  capability context.
- Docking tear-out preserves Entity identity while creating a new placement and resolving
  window-scoped Resources in the destination window.

The graph document remains authoritative. Paint projections, spatial indexes, route caches, and
visible-item sets are derived products, not competing stores.

## Mechanism and Policy

The reusable mechanism layer may own:

- pan and zoom transforms;
- stable node, port, and edge identity;
- geometry queries and spatial indexing;
- connection, selection, resize, and reconnect state machines;
- deterministic graph transactions and undo grouping;
- culling and cache inputs expressed as code-free values.

Application and recipe layers own:

- domain node and edge presentation;
- insertion search and candidate policy;
- context menus, toolbars, panels, and minimaps;
- command meaning, validation, persistence, and collaboration;
- visual tokens and product-specific accessibility labels.

A single superclass-like graph widget must not absorb these policies merely to make the demo API
shorter.

## Migration Exit Gates

The node graph can become a public vNext recipe only after it proves:

- one Entity-backed authority path with no compatibility model mirror;
- capability-scoped handlers with no retained callbacks;
- atomic window publication and tear-out behavior;
- exact Resource and Entity dependency invalidation;
- keyboard, pointer capture, focus, semantics, and accessibility behavior;
- bounded 10k-node pan, zoom, cull, hit-test, and local-edit costs;
- an independent application that uses only the public facade and host.

Until then, demos and package READMEs are internal behavior evidence. Do not use them as public
onboarding.

## Evidence

- [UI closure map](./ui-closure-map.md)
- [Public authoring contract](./adr/0334-public-authoring-and-element-lowering-v2.md)
- [Handler contexts](./adr/0341-capability-scoped-ui-handler-contexts.md)
- [Window publication](./adr/0344-view-placements-and-atomic-window-publication.md)
