# `fret-node`

Headless graph data structures and an experimental editor-grade node-graph implementation.

## Status

The graph model, geometry, selection, routing, and interaction tests are retained as mechanism
evidence. The checked-in UI binding and examples still use the frozen 0.1 authoring generation and
are not a supported vNext API. U21 owns migrating a deliberately chosen node-graph proof or
deleting the application-facing adapters.

Do not add another compatibility facade around the existing UI surface. New integration must use
the sole `Entity<View>` and `IntoElement` model after Window publication and advanced Element
contracts are complete.

## Features

- `headless`: graph model surfaces without UI integration;
- `ui` / `fret-ui`: frozen in-tree UI probe;
- `canvas-rstar`: optional spatial index for non-uniform large graphs;
- `app-integration`: frozen 0.1 command and binding helpers.

Upstream projects such as XyFlow and `egui-snarl` remain non-normative behavior references. Fret's
normative ownership contracts are [ADR 0334](../../docs/adr/0334-public-authoring-and-element-lowering-v2.md),
[ADR 0342](../../docs/adr/0342-frame-local-advanced-elements-and-sealed-node-dispatch.md), and the
[active architecture plan](../../docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md).
