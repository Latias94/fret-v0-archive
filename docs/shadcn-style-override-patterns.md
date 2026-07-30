# Recipe Style Override Rules

This page defines design-system-neutral rules for recipe style overrides. The current shadcn
implementation is deferred and its 0.1 Rust types are not the vNext public contract.

## Goals

- Keep defaults, variants, and call-site overrides visibly separate.
- Make precedence deterministic and cheap.
- Keep runtime state resolution generic while recipes own visual policy.
- Avoid a CSS selector language or deep object-merge system.

## Shape

A recipe may expose a small typed style value whose fields are optional override slots. Stateful
slots resolve against a closed set of semantic states such as hover, active, disabled, selected,
open, and focus-visible. Non-stateful metrics use ordinary optional typed values.

Do not expose internal retained-node state, renderer handles, callbacks, or application models in a
style value.

## Merge Semantics

- Merges are right-biased: an explicitly supplied later slot replaces the earlier slot.
- A stateful property is atomic; do not deep-merge its individual state entries implicitly.
- An absent override falls back to the recipe or theme default.
- Multiple override applications must have the same result as one merge in call order.

These rules keep precedence reviewable and prevent per-frame allocation or surprising partial
state inheritance.

## State Resolution

Compute semantic widget state once for a render attempt and reuse it across style slots. Focus-ring
policy keys off focus-visible, not merely focused. Persistent selection and open state remain
distinct from transient hover and active state.

State resolution consumes code-free facts. It must not retain a closure, borrow a handler context,
or mutate domain state.

## Boundaries

- Theme and token mechanisms own typed lookup and revision observation.
- Headless and primitive layers own semantic interaction state.
- Recipe crates own default colors, metrics, variants, and fallback policy.
- Applications may supply typed overrides but do not reach renderer internals.

Add a new override slot only when a stable use case cannot be expressed with a semantic token or an
existing typed property.

## References

- [Style tokens](./shadcn-style-token-conventions.md)
- [State-driven style resolution](./adr/0219-state-driven-style-resolution-v1.md)
- [Focus-visible semantics](./adr/0061-focus-rings-and-focus-visible.md)
