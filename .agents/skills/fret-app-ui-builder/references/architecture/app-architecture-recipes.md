# vNext App Architecture Patterns

Fret does not yet ship a supported vNext scaffold or copyable runtime-integration recipe. Until
U22 closes the facade, host, and documentation together, use these ownership patterns to review
internal migration code; do not present 0.1 helpers as public guidance.

## State and services

- Persistent domain and UI state belongs to an `Entity<T>` or a field of an Entity-backed `View`.
- Ambient clients, pools, configuration, and query services belong to explicitly scoped
  `Resource` declarations.
- Feature registration and replacement belong to transactional `Extension` contributions.
- Subtree-only presentation context is frame-local and must not enter retained arbitrary typed
  state.

## Asynchronous work

- Imperative work started from an Entity update is an owner-bound `Task`.
- Long-lived streams are owner-bound `Subscription` declarations with code-free descriptors.
- Background results cross into the runtime as data and validate owner, epoch, scope, and current
  placement before mutation.
- Closing the owner or scope cancels work, rejects late completion, and quiesces before code
  replacement.

## Query and persistence

- Query clients are Resources; observable cache entries are Entities.
- Query keys use stable structural values, not process-local `TypeId`.
- Writes remain explicit mutations and invalidate named query keys or namespaces after success.
- Database transactions finish off the UI thread; only data results cross the apply boundary.
- Polling and retry are explicit policy, never an accidental consequence of render cadence.

## UI publication

- Rendering reads state immutably and records exact Entity/Resource dependencies.
- Failed Resource lookup or child lowering leaves the current Window publication intact.
- Handlers retain `HandlerId` plus sealed metadata; callback code stays in owner/epoch registries.
- Window-local sources and interaction state belong to the placement, not the Entity identity.

## References

- `docs/adr/0334-public-authoring-and-element-lowering-v2.md`
- `docs/adr/0335-scoped-resources-and-transactional-extensions.md`
- `docs/adr/0336-owned-runtime-code-and-code-free-retention.md`
- `docs/adr/0339-query-resource-ownership-and-cache-lifecycles.md`
- `docs/adr/0344-view-placements-and-atomic-window-publication.md`
- `docs/service-injection-and-overrides.md`
