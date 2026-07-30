# Viewport Panel Status

Viewport panels are the Tier A integration path for engine rendering, video, and other GPU-heavy
content. The stable architectural contract is documented in
[Embedded Viewport Contract](./interop-tier-a-embedded-viewport.md).

The checked-in viewport helpers, demo drivers, and renderer registration APIs belong to the frozen
0.1 integration generation. They remain useful implementation evidence, but they are not a
supported vNext application path.

## vNext Requirements

- UI refers to foreign content by stable render-target identity, never concrete GPU handles.
- `fret-render` owns backend-neutral target, frame, result, and release contracts.
- renderer implementations own devices, queues, textures, uploads, and presentation.
- target hosts own Window or Canvas lifetime and wait for exact renderer release acknowledgement.
- UI placements own layout, clipping, focus, semantics, and input-forwarding boundaries.
- docking tear-out republishes the placement in the destination Window without changing Entity
  identity.

Do not extend the migration driver or expose its concrete renderer access as a public convenience.
The replacement must land through the vNext host and renderer boundaries.

## Evidence Before Support

- scale-factor, resize, clipping, transform, and color-space conformance;
- pointer, wheel, keyboard, focus, capture, and modal-barrier behavior;
- target loss, replacement, retirement, and shutdown teardown;
- multi-window movement without stale target or handler use;
- worst-frame, upload, and retained-memory evidence;
- one independent application using only the public facade and host.

## References

- [Embedded viewport contract](./interop-tier-a-embedded-viewport.md)
- [Viewport scene semantics](./adr/0007-viewport-surfaces.md)
- [Viewport input forwarding](./adr/0025-viewport-input-forwarding.md)
- [Host and renderer topology](./adr/0338-vnext-crate-topology-and-host-boundaries.md)
- [Atomic Window publication](./adr/0344-view-placements-and-atomic-window-publication.md)
