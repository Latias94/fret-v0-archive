# `fret-ui-shadcn`

Shadcn/ui-inspired recipe and taxonomy crate for Fret.

## Status

The current package is an internal 0.1 behavior and visual-parity corpus, not a supported vNext
authoring surface. Its component semantics, accessibility outcomes, tokens, and focused tests are
valuable; its app installers, conversion helpers, and examples are frozen migration inputs.

U14 establishes the headless policy and primitive owners. U16 then migrates representative recipes
to `RenderOnce`/`IntoElement` and deletes the old authoring paths wave by wave. Until that happens,
do not publish a quick start, broaden the facade, or add another compatibility conversion trait.

The durable ownership split is:

- `fret-ui`: UI mechanisms and capability-limited element lowering;
- `fret-ui-headless`: reusable interaction state machines;
- `fret-ui-primitives`: design-system-neutral composition policy;
- `fret-ui-shadcn`: shadcn naming, visual recipes, and source-aligned defaults.

Behavior references remain shadcn/ui, Radix Primitives, Base UI, Floating UI, cmdk, and WAI-ARIA
APG. They define expected outcomes, not Fret's runtime architecture.

See [ADR 0334](../../docs/adr/0334-public-authoring-and-element-lowering-v2.md), the
[reference stack](../../docs/reference-stack-ui-behavior.md), and the
[active architecture plan](../../docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md).
