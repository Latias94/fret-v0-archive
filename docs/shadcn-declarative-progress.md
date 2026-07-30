# Shadcn Ecosystem Status

The shadcn-aligned ecosystem is deferred while the vNext runtime, UI publication, renderer, hosts,
facade, and independent consumer are incomplete. Existing recipes and gallery pages remain useful
behavior evidence, but they are not a supported authoring surface and do not define the vNext
programming model.

This page is intentionally not a component-by-component progress tracker. Source, focused tests,
and generated conformance artifacts already provide that inventory; copying their counts and status
into Markdown created a large second truth source.

## Durable Boundaries

- `fret-ui` owns generic layout, input, focus, semantics, overlay, text, and paint mechanisms.
- `fret-ui-headless` owns renderer-independent interaction state machines.
- `fret-ui-primitives` owns design-system-neutral interaction and composition policy.
- `fret-ui-shadcn` owns shadcn naming, tokens, visual recipes, and source-aligned defaults.
- Applications own product-specific state, commands, persistence, and domain behavior.

Recipe convenience must not add policy branches to the runtime or create a second state,
invalidation, overlay, or handler doctrine.

## vNext Integration Target

- Stateful recipe roots observe and mutate `Entity` state through `ViewCx` and `UpdateCx`.
- Stateless recipes implement `RenderOnce` and lower children through `IntoElement`.
- Shared tokens and services are scoped Resources.
- Feature families register through Extensions with stable contribution IDs.
- Interaction bindings retain HandlerIds plus sealed metadata, never callbacks or typed model
  values.
- Window publication owns focus, overlay, semantics, and interaction products atomically.

The frozen application contexts, conversion traits, builders, and compatibility models in the
current recipe crates are migration inputs. Do not widen or document them as parallel vNext API.

## Preserved Evidence

The following remain useful while the ecosystem is deferred:

- headless state-machine tests in `ecosystem/fret-ui-headless`;
- primitive behavior tests in `ecosystem/fret-ui-primitives` and the current migration packages;
- recipe tests in `ecosystem/fret-ui-shadcn`;
- APG, Radix, Floating UI, cmdk, and shadcn source comparisons;
- browser-computed geometry fixtures under `goldens/shadcn-web`;
- focused diagnostics scripts that prove keyboard, focus, dismissal, semantics, and placement
  outcomes.

Read [the behavior reference stack](./reference-stack-ui-behavior.md) for source priority and
[the web-golden workflow](./shadcn-web-goldens.md) for fixture reproduction.

## Reactivation Gates

Resume broad recipe migration only after:

1. the twelve-noun facade and at least one target host are usable from an independent application;
2. HandlerId-based interaction and atomic Window publication replace retained callbacks;
3. headless policy and neutral primitive owner crates exist in the release graph;
4. one vertical workbench path proves command, dialog, table, docking, IME, and accessibility;
5. component conformance can be derived from source and tests without a hand-maintained Markdown
   matrix.

When work resumes, migrate one behavior family at a time and delete its displaced implementation
in the same wave. Do not restore the historical per-component status ledger.

## References

- [vNext architecture](./architecture.md)
- [Implementation alignment](./adr/IMPLEMENTATION_ALIGNMENT.md)
- [Crate topology](./adr/0338-vnext-crate-topology-and-host-boundaries.md)
- [Capability-scoped handlers](./adr/0341-capability-scoped-ui-handler-contexts.md)
- [UI closure map](./ui-closure-map.md)
