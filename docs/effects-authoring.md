# Effect and Viewport Rendering Contracts

Fret has stable scene semantics for bounded post-processing effects and embedded render targets.
The public vNext element wrappers are not yet complete, so this page describes the mechanism and
ownership contract rather than a copyable application API.

## Two Rendering Tiers

### Tier B: scene effects

Use a bounded scene effect for UI-native blur, color adjustment, pixelation, shadows, and similar
post-processing. The UI scene emits balanced push/pop operations around content. Effect bounds are
computation bounds, not implicit clips; clipping comes from the ordinary clip stack.

### Tier A: embedded render targets

Use an embedded render target for video, game engines, custom shader pipelines, and other workloads
that own substantial rendering. The foreign renderer records into a registered target and Fret
composites it through a stable render-target ID. UI and ecosystem crates do not receive concrete
GPU device, queue, texture, or surface handles.

## Effect Semantics

- Backdrop effects sample already-rendered content behind the effect boundary.
- Content filters render their subtree into an intermediate and filter that result.
- Quality selection must be deterministic and observable when budgets force degradation.
- Color-adjust values use multiplicative identity values; degradation must not silently change the
  color model.
- Pixelation is anchored to effect bounds so translated and nested effects keep a stable local
  pixel grid.
- Effects compose with the same transform, clip, opacity, ordering, and color-space contracts as
  ordinary scene operations.

## Scheduling

Animation ticks, timers, and redraw requests belong to owner-bound runtime work. They must enter the
same host scheduling and Window publication pipeline as other UI invalidation. Renderer utilities
must not create a second app-visible timer or frame scheduler.

## Recipe Ownership

`fret-ui` owns portable scene and effect mechanisms. Renderer implementations own pipelines,
intermediates, target pools, and degradation telemetry. Ecosystem recipes own visual tokens,
defaults, and product-specific composition.

Recipes should expose semantic options and stable token keys rather than concrete GPU objects.
App- or Extension-owned token namespaces must remain explicit; a global mutable theme singleton is
not part of the vNext state doctrine.

## Required Evidence

- balanced scene operations under early return and failed attempts;
- transform, clip, opacity, and nested-effect conformance;
- target loss, resize, and Window retirement teardown;
- deterministic degradation and diagnostic reason codes;
- backend parity for supported operations;
- worst-frame, intermediate-memory, and upload measurements;
- accessibility and input behavior for embedded interactive surfaces.

Existing effect recipes and demos are useful renderer evidence, but their 0.1 construction helpers
are not public onboarding.

## References

- [Effect-layer scene semantics](./adr/0117-effect-layers-and-backdrop-filters-scene-semantics-v1.md)
- [Effect recipes and tier selection](./adr/0134-effect-recipes-and-tier-selection-v1.md)
- [Viewport surfaces](./adr/0007-viewport-surfaces.md)
- [Host and renderer boundaries](./adr/0338-vnext-crate-topology-and-host-boundaries.md)
- [Embedded viewport contract](./interop-tier-a-embedded-viewport.md)
- [Renderer inspection](./renderdoc-inspection.md)
