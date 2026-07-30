# Radix Behavior Alignment

Radix is a behavior reference for transient surfaces and composite controls. Fret ports observable
outcomes, not React components, DOM structure, or source API. This page records durable alignment
rules; current 0.1 recipe packages are migration evidence only.

## Ownership Split

- `fret-ui` owns generic layers, hit testing, capture, focus, semantics, outside-press observation,
  placement geometry, scrolling, and input routing.
- `fret-ui-headless` owns renderer-independent state machines.
- `fret-ui-primitives` owns design-system-neutral interaction composition.
- recipe crates own naming, visual tokens, defaults, and product-specific composition.

No component-specific dismissal, selection, typeahead, or model-write policy belongs in the UI
mechanism kernel.

## Concept Mapping

| Radix concept | Fret mechanism | Policy owner |
| --- | --- | --- |
| Portal | Window-scoped ordered layer roots | primitive or recipe chooses the destination layer |
| Presence | owner-bound time and publication membership | headless mount/unmount state machine |
| DismissableLayer | outside-press and key facts | primitive decides dismissal and propagation |
| FocusScope | focus scopes and traversal barriers | primitive decides trap and restoration policy |
| RovingFocus | focusable-item discovery and focus requests | headless navigation and typeahead policy |
| Popper | anchored placement geometry | primitive selects flip, shift, size, offset, and arrow policy |
| Collection | semantics nodes and relationships | primitive defines item order, disabled state, and selection |
| Active descendant | semantics relationship and accessibility bridge | composite recipe owns highlighted item state |

Fret uses Window publications instead of DOM portals. Every overlay, focus, semantics, and handler
product must belong to the same publication generation.

## Required Outcomes

- Escape, outside press, focus loss, and nested-overlay dismissal are deterministic.
- Modal barriers constrain hit testing, focus, keyboard routing, and semantics together.
- Closing restores focus only to a still-valid target in the current publication.
- Menus and listboxes implement disabled-item skipping, Home/End, orientation, direction, and
  typeahead consistently.
- Pointer-grace behavior does not steal capture or keep stale placements alive.
- Placement exposes explicit side, alignment, collision, size, and arrow results.
- Accessibility relationships do not depend on visual wrapper structure.
- Reduced motion preserves lifecycle and focus outcomes.

## vNext Handler Boundary

Interactions retain HandlerIds plus sealed metadata. Invocation validates owner, epoch, event kind,
target, placement, and Window publication before constructing a narrow capability context. Recipe
code cannot retain that context or reach a mutable application host.

## Evidence Strategy

Use headless unit tests for state machines, mechanism tests for routing and publication, and focused
browser-reference fixtures for geometry. A component count or screenshot alone is not parity
evidence.

## References

- [Behavior reference stack](./reference-stack-ui-behavior.md)
- [Overlay policy](./adr/0067-overlay-policy-architecture-dismissal-focus-portal.md)
- [Focus scopes](./adr/0068-focus-traversal-and-focus-scopes.md)
- [Outside press](./adr/0069-outside-press-and-dismissable-non-modal-overlays.md)
- [Capability-scoped handlers](./adr/0341-capability-scoped-ui-handler-contexts.md)
- [Web golden workflow](./shadcn-web-goldens.md)
