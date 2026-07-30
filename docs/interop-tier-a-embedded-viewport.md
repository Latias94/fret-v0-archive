# Embedded Viewport Contract

Embedded viewports are the Tier A interop boundary for video, game engines, design canvases, and
other renderers that should not be translated into Fret elements. This is a mechanism contract,
not a supported application cookbook. The vNext host and public composition path are incomplete.

## Ownership

- The foreign renderer owns its scene, simulation, and rendering policy.
- A renderer implementation owns concrete GPU objects and target registration.
- The target host owns native or browser target lifetime and normalized input ingress.
- Fret UI owns layout, clipping, focus, semantics, and the logical rectangle occupied by the
  embedded surface.
- Application policy owns which events are forwarded and how coordinate transforms are applied.

Concrete GPU handles must not cross the backend-neutral `fret-render` boundary or become fields on
UI elements.

## Frame Contract

1. The foreign renderer records into an offscreen target identified by a stable render-target ID.
2. Fret publishes a viewport-surface scene operation that references the ID and a logical UI rect.
3. The render driver resolves the ID for the current target generation and composites it under the
   same clip and transform rules as other scene operations.
4. Target replacement waits for exact renderer release acknowledgement before native resources are
   destroyed or reused.

The offscreen target, UI placement, and host target have distinct lifetimes. Treating them as one
object makes resize, multi-window movement, and live-code replacement unsafe.

## Input Contract

Input forwarding is explicit policy, not automatic passthrough:

- convert window-logical coordinates into viewport-local coordinates;
- preserve pointer identity, buttons, modifiers, wheel phase, and capture state;
- forward events only when hit testing, modal barriers, and capture ownership permit it;
- release foreign capture when the placement or window publication retires;
- expose an accessibility fallback or semantic representation for essential controls.

Docking tear-out must rebind the placement to the destination window without changing the
application Entity identity. The destination publication resolves window-scoped Resources again.

## Required Evidence

A supported vNext adapter requires:

- resize and scale-factor conformance;
- clip, transform, and color-space correctness;
- pointer, wheel, keyboard, focus, and capture tests;
- target-loss and window-retirement teardown tests;
- multi-window movement without stale target or handler use;
- bounded frame-time and upload evidence for the intended workload.

Until those gates close, existing embedded-viewport demos and adapters are migration evidence only.

## References

- [Host and renderer ownership](./adr/0338-vnext-crate-topology-and-host-boundaries.md)
- [Window publication](./adr/0344-view-placements-and-atomic-window-publication.md)
- [Docking and viewport closure](./ui-closure-map.md)
- [Viewport input forwarding](./adr/0025-viewport-input-forwarding.md)
