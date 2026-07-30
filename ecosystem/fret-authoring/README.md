# `fret-authoring`

> [!WARNING]
> Frozen 0.1 compatibility package. It is not a vNext authoring layer.

This crate currently contains the old `UiWriter` frontend bridge. U21 must either migrate a
remaining consumer to the sole `RenderOnce`/`IntoElement` and `Entity<View>` model or delete the
package. No new public traits, adapters, or examples should be added here.

See [ADR 0334](../../docs/adr/0334-public-authoring-and-element-lowering-v2.md) and the
[active architecture plan](../../docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md).
