# Fearless Refactoring on vNext

Fret is replacing its 0.1 application model with the vNext contracts accepted by ADRs 0334-0344.
This page describes the refactoring discipline for that target. It is not an application tutorial:
there is no supported copyable application path until U22 publishes the facade, host, scaffold, and
independent-consumer proof together.

## Stable Target

Ordinary application control flow is limited to twelve nouns:

- identity and mutation: `Entity`, `UpdateCx`;
- stateful UI: `View`, `ViewCx`;
- stateless UI and lowering: `RenderOnce`, `ComponentCx`, `IntoElement`;
- ambient state and feature composition: `Resource`, `Extension`, `ExtensionPoint`;
- owned work: `Task`, `Subscription`.

These names define the intended mental model, not a promise that every implementation slice is
complete. Check [implementation alignment](./adr/IMPLEMENTATION_ALIGNMENT.md) before relying on a
surface.

## Refactoring Rules

### Keep one state doctrine

- Use `Entity<T>` for independently mutable values and stateful views.
- Use `Resource` for scope-resolved ambient services or shared policy.
- Use ordinary Rust values for frame-local and stateless composition.
- Do not introduce another model store, global registry, local-state wrapper, or notification
  doctrine.

Rendering observes state immutably. Mutations occur through `UpdateCx`, advance revision once, and
drive invalidation from the dependency that was actually observed.

### Keep capabilities narrow

`ViewCx`, `ComponentCx`, and handler contexts expose only the authority needed for their phase.
They must not become aliases for a mutable application host. A convenience method is acceptable
only when its required capability, lifetime, and failure behavior stay explicit.

### Own executable work

Callbacks, futures, subscriptions, timers, handlers, and extension contributions carry owner and
code-epoch provenance. Closing an owner quiesces its work before replacement. Retained window and
renderer products contain sealed data and generational identifiers, not executable code or typed
values with patch-domain drop glue.

### Publish windows atomically

A replacement window generation is prepared detached, validated, and exposed by one head swap.
Layout, input, focus, semantics, accessibility, caches, virtualized state, and renderer products
must agree on the same publication. A failed attempt leaves the current publication untouched.

### Preserve behavior, not obsolete wrappers

The characterized layout, input, focus, text, semantics, paint, rendering, docking, and diagnostics
mechanisms are valuable behavior evidence. Preserve those outcomes while deleting compatibility
facades, duplicate ownership paths, broad contexts, and stale tutorials that merely expose the old
structure.

## Package Boundaries

- `fret-runtime` owns Entity identity, scoped Resources, Extensions, owned work, handlers, and
  window publication authority.
- `fret-ui` owns UI mechanisms, element lowering, retained window products, and code-free caches.
- `fret-render` owns backend-neutral frame and target contracts.
- renderer implementations own concrete GPU APIs.
- target hosts own event loops and native or browser target lifetime.
- headless and primitive crates own reusable interaction policy; recipes own visual policy.
- `fret` composes these owners without reimplementing them.

Use [architecture](./architecture.md), [golden architecture](./golden-architecture.md), and the
[crate boundary guide](./crate-usage-guide.md) when choosing an owner.

## Migration Discipline

1. Define or amend the hard contract in the owning ADR.
2. Add behavior evidence at the narrowest owner boundary.
3. Migrate one vertical consumer through the target path.
4. Delete the displaced implementation, tests that only lock it, and its public documentation in
   the same wave.
5. Update implementation alignment and workstream evidence; do not copy volatile progress into
   public architecture pages.

Do not add compatibility aliases, a second prelude, or parallel public examples to make migration
look incremental. Compile failures are useful when they point directly at the single replacement
model.

## Review Questions

Before accepting a refactor, ask:

- Does this create a second identity, state, invalidation, or service doctrine?
- Can retained state outlive executable code that created it?
- Can one window expose products from different generations?
- Does a context grant more authority than the operation requires?
- Is policy leaking into a mechanism crate?
- Is an internal demo or migration adapter being presented as a supported user path?
- Can the obsolete implementation and its documentation be deleted now?

The active ordering and release gates live in the
[vNext plan](./plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md). Contract decisions
live in ADRs; execution journals and historical workstreams are evidence, not current guidance.
