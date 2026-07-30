# Service Injection and Overrides on vNext

Fret uses scoped `Resource` values for ambient services and shared policy. Feature packages install
Resources and other contributions through transactional `Extension` commits. This document records
the target ownership rules; it is not a tutorial for the frozen 0.1 application host.

## Resource Scope

Resources are resolved from the consumer's Window, Workspace, and App scopes. Choose the narrowest
scope that owns the value's lifetime:

- App: process-wide clients, registries, and immutable configuration;
- Workspace: document-set services, indexes, collaboration sessions, and workspace policy;
- Window: renderer-adjacent policy, window-local commands, and presentation services.

Every Resource declaration has a stable explicit ID, an allowed scope set, and a retention policy.
Rust `TypeId` is not durable identity and must not define public service slots.

## Ownership Rules

- Use `Entity<T>` for independently mutable domain or UI state.
- Use `Resource` for ambient, scope-resolved services or shared policy.
- Use `Extension` for attributable feature registration and replacement.
- Use `Task` or `Subscription` for asynchronous work tied to an owner and code epoch.
- Use frame-local provider state for subtree presentation context once that vNext path is complete.

A Resource is not a second Entity store. Updating a Resource advances that slot's revision;
observing it records the exact scoped dependency. Entity mutation and Resource mutation therefore
remain distinct and diagnosable.

## Extension Installation

An Extension stages an inert contribution graph before making it visible. Validation must reject
duplicate IDs, invalid dependencies, scope mismatches, dependency cycles, and ownership conflicts.
One commit publishes the complete contribution set. Closing the Extension quiesces handlers,
tasks, subscriptions, and dependent work before reverse-topology teardown.

Do not let ecosystem crates mutate global registries piecemeal during installation. Partial
visibility makes replacement, rollback, and live-code safety impossible to reason about.

## Missing Resources

A render attempt that requires an absent Resource must fail without replacing the current Window
publication. The target recovery path records placement-owned missing interest and schedules one
deduplicated retry when the relevant slot appears. A stale placement or superseded attempt cannot
trigger work.

This recovery contract is not fully implemented. Check
[implementation alignment](./adr/IMPLEMENTATION_ALIGNMENT.md) before treating missing-Resource
recovery as available.

## Subtree Context

Direction, density, inherited visual tokens, and similar subtree policy should use a frame-local,
lexically scoped provider mechanism. Provider values must not leak into retained code-free products
as arbitrary typed values or callbacks. Until the vNext provider stack is complete, do not publish
the old retained element-state helpers as a current application pattern.

## Async and Query Services

- Executor handles, HTTP clients, database pools, and query clients belong in explicit Resources.
- Query cache services are Resources; observable query entries are Entities.
- Query keys use stable value identity, not process-local type identity.
- Fetch and mutation work runs as owner-bound Tasks or Subscriptions.
- Closing the owning scope cancels work and rejects late completion.
- Mutation-to-query invalidation names the affected key or namespace explicitly.

Fret does not currently ship a supported Tokio, Reqwest, SQLite, or SQLx application tutorial. The
old guides coupled these services to the retired authoring context and were deleted rather than
carried forward as misleading examples.

## References

- [Scoped Resources and transactional Extensions](./adr/0335-scoped-resources-and-transactional-extensions.md)
- [Owned runtime code](./adr/0336-owned-runtime-code-and-code-free-retention.md)
- [Query ownership](./adr/0339-query-resource-ownership-and-cache-lifecycles.md)
- [Window publication](./adr/0344-view-placements-and-atomic-window-publication.md)
