# Capability-Scoped Interaction Handlers

Interaction policy belongs to components and recipes; `fret-ui` owns generic input, focus,
semantics, layer, and dispatch mechanisms. The frozen 0.1 action-hook helpers are migration inputs,
not the vNext authoring contract.

## Target Flow

```text
View render
  -> register owner-bound handler
  -> retain HandlerId plus sealed binding metadata
  -> publish one Window generation
  -> validate ingress and publication membership
  -> construct one narrow capability context
  -> invoke synchronously
  -> commit typed results or reject the event
```

Retained UI products never store callback code, captured typed values, futures, or drop glue.
Handlers live in the runtime registry under an owner and code epoch.

## Authoring Boundary

`ViewCx::listener` is the ordinary registration path for stateful views. It resolves the view
Entity at invocation time rather than retaining a closure that captures the view. Stateless
components may bind handlers through `ComponentCx` only where the contract supplies an explicit
owner.

The API must not require authors to implement host capability traits, reach a mutable application
object, or choose between callback and handler-ID variants.

## Concrete Contexts

Different event classes receive different closed authority sets:

- `ActionCx`: checked Entity and Resource access plus common semantic UI requests;
- `FocusActionCx`: focus movement and restoration in addition to ordinary action authority;
- `PointerActionCx`: bounds, cursor, capture, pointer invalidation, and drag initiation;
- `DragActionCx`: active internal drag observation and transitions;
- `ExternalDragActionCx`: normalized external drag metadata and negotiation;
- `CommandAvailabilityActionCx`: read-only snapshots and typed availability output.

These are concrete contexts, not an extensible capability hierarchy. Adding authority requires an
explicit contract review.

## Mechanism and Policy Split

Runtime mechanisms may report facts such as activation, pointer phase, outside press, focus handoff,
or roving-navigation intent. Component and recipe layers decide what those facts mean:

- whether activation toggles or selects domain state;
- whether an overlay closes and where focus returns;
- how typeahead matches and expires;
- how disabled items and roving entry are interpreted;
- which command or Extension contribution handles the event.

Policy-specific branches and model writes do not belong in the retained dispatch kernel.

## Invocation Validation

Before invocation, validate the handler ID, signature, owner, code epoch, event kind, target,
current Window publication, and placement membership. Resolve Entity and Resource dependencies only
after that validation. Stale, closing, or mismatched handlers fail closed.

Handler contexts are synchronous and cannot escape. Deferred work must become an owner-bound Task
or Subscription rather than retaining the context.

## Current Status

The target HandlerId registry and capability contexts are only partially implemented. Existing
element action helpers still characterize useful interaction behavior, but they must not be taught
as the public vNext surface. Follow [implementation alignment](./adr/IMPLEMENTATION_ALIGNMENT.md)
and the active workstream for actual availability.

## References

- [Capability-scoped handler contexts](./adr/0341-capability-scoped-ui-handler-contexts.md)
- [Owned code and code-free retention](./adr/0336-owned-runtime-code-and-code-free-retention.md)
- [Window publication](./adr/0344-view-placements-and-atomic-window-publication.md)
- [Overlay policy boundary](./adr/0067-overlay-policy-architecture-dismissal-focus-portal.md)
