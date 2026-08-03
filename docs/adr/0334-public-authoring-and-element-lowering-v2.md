# ADR 0334: Public Authoring, Entity/View Identity, and Element Lowering v2

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "partially-aligned",
  "vnext_contract_domains": [
    "element-lowering",
    "entity-view-identity",
    "public-authoring"
  ],
  "supersedes": [
    "0031",
    "0039",
    "0051",
    "0085",
    "0086",
    "0110",
    "0187",
    "0213",
    "0223",
    "0269",
    "0308",
    "0319"
  ],
  "amends": [
    "0028",
    "0160",
    "0165",
    "0212"
  ],
  "amended_by": [
    "0341"
  ]
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Partially aligned

Date: 2026-07-12

Last amended: 2026-08-04

Decision owner: public authoring, Entity/View identity, and the sole element-lowering call-site
contract.

Implementation status is maintained only in
[`IMPLEMENTATION_ALIGNMENT.md`](IMPLEMENTATION_ALIGNMENT.md). Execution state belongs to the
[active plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) and
[workstream](../workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json).

## Context

Fret exposed overlapping render traits, state stores, host-generic contexts, conversion helpers,
and low-level erased elements. Implementing a nominal stateless component did not guarantee direct
composition through `.child(...)`, and persistent state could hide in elements or hooks without an
independent lifetime.

vNext needs one ordinary authoring language with explicit state identity, scoped authority, one
stateful render path, one stateless render path, and one child-conversion contract. Advanced
mechanisms remain possible, but they cannot become a second component model or retain patch-domain
code across frames.

## Decision

### Public vocabulary

The ordinary control-plane vocabulary is limited to twelve nouns:

1. `Entity`
2. `View`
3. `ViewCx`
4. `UpdateCx`
5. `RenderOnce`
6. `ComponentCx`
7. `IntoElement`
8. `Resource`
9. `Extension`
10. `ExtensionPoint`
11. `Task`
12. `Subscription`

This is a teaching budget, not a limit on all public Rust types. IDs, weak handles, fragments,
events, actions, capability-scoped handler contexts, renderer contracts, diagnostics, and advanced
`Element` machinery live in focused modules. Raw source activation, runtime tickets, placement
coordinates, and execution ports are integration machinery, not ordinary authoring nouns.

Pre-vNext state, extension, facade, host-generic, and app-driver families are removed after their
consumers migrate; they are not parallel doctrines.

### Entity is dynamic state identity

`Entity<T>` is the sole independently allocated mutable value identity in the ordinary model. It
provides:

- a stable generational `EntityId` within one process epoch;
- typed strong and weak handles, deterministic last-strong release, and stale-upgrade failure;
- owner and `CodeEpoch` attribution;
- revision tracking and precise observation;
- main-thread mutation only through `UpdateCx<T>`;
- deterministic same-Entity reentrant-update rejection;
- unwind-safe restoration before panic propagation.

Dropping the last strong handle during an update cannot expose a half-removed entry. The update
finishes or unwinds, then final release occurs exactly once. No typed Entity or user destructor
crosses a code epoch. `TypeId` may index values inside one epoch, but is never stable identity.

Dynamic Entity allocation is an owner-bound update capability:

```rust,ignore
match cx.try_new_entity(Editor::new(document)) {
    Ok(editor) => self.tabs.push(editor),
    Err(rejected) => self.pending_editor = Some(rejected.into_value()),
}
```

Only `UpdateCx` exposes `try_new_entity`. The call validates the current runtime gate, creator
origin, epoch, and lifetime domain before taking ownership of the value, then creates a sibling
Entity owner within that domain rather than a child owner of the invoking Entity. The creator
authorizes allocation but does not own the new Entity's lifetime: any surviving strong handle keeps
it alive after the creator closes. The Entity cannot outlive its Application or Extension-session
lifetime domain or cross its epoch; domain close makes any surviving handle stale before destroying
the value. The current Resource scope is not inherited because an Entity may move between placements
and Windows. Rejection returns the original unowned value and leaves no Entity slot, owner, or code
carrier behind. A later author error or panic does not roll back a successful allocation; ordinary
strong-handle lifetime applies within the domain.

`ViewCx`, `ComponentCx`, read-only contexts, and event-time action contexts have no direct allocation
method. An action may allocate only after entering an exact checked Entity update and receiving its
`UpdateCx`.

### View is the stateful render contract

Stateful UI stores identity-local state and child Entity handles in a type implementing `View`, and
the runtime renders it only through `Entity<V>`:

```rust,ignore
pub trait View: 'static {
    fn render(&self, cx: &mut ViewCx<Self>)
        -> impl IntoElement + use<Self>;
}
```

The result is one owned root and does not borrow `ViewCx` after return. Entity and Resource reads
join the current placement attempt. Identity-local persistent state lives in `V`; independently
owned stateful children are explicit Entities. `ViewCx::listener` binds the current Entity and
later re-enters it through `UpdateCx<V>` without requiring manual weak-handle capture.

One Entity may be mounted in several placements or Windows. The placements share state identity
but have independent Window Resources, observations, subscriptions, and retirement. Placement
ownership and atomic visibility follow ADR 0344.

The signature shows the current pinned toolchain spelling, but the contract freezes ownership, not
those tokens. The returned value may depend on `Self`'s type and own moved or cloned data, but it
cannot borrow `self`, `ViewCx`, or another frame-local context. An implementation may use a narrower
capture when Rust permits it; a future language spelling replaces `+ use<Self>` here only when it
preserves the same trait-level non-escape semantics under compile fixtures.

### RenderOnce is the stateless contract

```rust,ignore
pub trait RenderOnce: Sized + 'static {
    fn render_once(self, cx: &mut ComponentCx<'_>)
        -> impl IntoElement + use<Self>;
}
```

`RenderOnce` consumes its value exactly once. It grants no independent identity, persistent local
state, caller-supplied element ID, task lifetime, or hidden observer lifetime. Precise return-type
capture prevents the result from retaining `ComponentCx`.

### IntoElement is the sole child conversion

The framework reserves the blanket lowering in substance:

```rust,ignore
impl<T: RenderOnce> IntoElement for T {
    type Element = RenderOnceElement<T>;

    fn into_element(self) -> Self::Element {
        RenderOnceElement::new(self)
    }
}
```

This guarantees direct composition without a derive, host generic, ID, context argument, adapter,
or explicit conversion:

```rust,ignore
container()
    .child(Badge::new("direct"))
    .children([Badge::new("first"), Badge::new("second")])
```

Framework primitives and advanced types may implement `IntoElement` directly. A type cannot
implement both `RenderOnce` and `IntoElement`; the coherence conflict intentionally forces a choice
between stateless component lowering and advanced conversion.

### Structural, keyed, and conditional children

`.children(...)` is for a fixed structural sequence. It accepts arrays, tuples, or another sealed
compile-time `StaticChildren` family whose arity and order are part of the parent structure. It does
not accept `Vec`, arbitrary `IntoIterator`, mapped iterators, or another runtime-sized collection.

Every runtime-sized, insertable, removable, filterable, or reorderable collection uses
`.keyed_children(...)`. Its key is author-owned identity, not display position. Duplicate keys reject
the detached candidate before publication and report the author callsite, a stable non-reversible key
fingerprint, and the duplicate indexes. Diagnostics do not require `Debug` or expose the key value.
Head insertion, deletion, and reorder preserve each surviving key's logical child and placement
identity. ADR 0344 then preserves only eligible and compatible focus, scroll, and observation
continuity. Handler IDs and other publication-generation products may be regenerated, but every new
binding must remain attached to the same keyed logical target.

Identity does not rely on a bare `Hash` result. Author keys lower through a sealed `ElementKey`
representation with canonical code-free equality; supported scalar/string/tuple forms and an
explicit stable-byte constructor cover downstream keys without permitting arbitrary process-local
`Hash` implementations. The retained identity stores or indexes that canonical key, while hashes are
only acceleration and diagnostic fingerprints. Different canonical keys that share a hash never
alias, and a collision path must compare exact canonical equality or fail closed before publication.

Conditional composition is explicit but does not require erasure:

- `optional_child(Option<T>)` is the sole zero-or-one child combinator;
- a sealed `EitherElement<A, B>` represents two heterogeneous exclusive branches;
- `Fragment` remains the explicit zero-or-more root value.

`Option<T>` does not implement `IntoElement`, so absence cannot silently become a root. Optional
absence reserves only a structural coordinate for later siblings; it publishes no live placement,
handler, observation, or interaction target. A Some-to-None transition fully retires the old branch.
The two branches of an `EitherElement` have distinct branch identity and cannot alias when the
condition changes; switching branches retires the old branch before the new one becomes current.
Loading, error, and content branches therefore remain statically typed without `AnyElement`, boxing,
or an extra wrapper component.

### Advanced Element remains frame-local

Advanced primitives may implement `Element` and `IntoElement` directly. Lowering writes exactly
one root into a caller-owned output sink; only explicit `Fragment` lowering may emit multiple
roots. Advanced values and associated layout/prepaint state remain in the counted frame arena and
are destroyed before a live-code safe point. Retained products contain only sealed code-free data
and stable generational IDs. ADR 0342 owns the detailed lifecycle.

Virtual-list row code also executes only through normal View rendering; ADR 0343 forbids retained
factories and runtime mini-reconciliation.

### Contexts expose bounded authority

`ViewCx<V>` may read the View and scoped Resources, compose elements and child Entities, record
dependencies, reserve owner-bound listeners, declare stable-keyed placement subscriptions, and
read authoring environment inputs. It cannot expose mutable `Application` access.

`UpdateCx<T>` owns one checked Entity update. It may create an independently owned Entity, use scoped
Resources and explicitly owned child Entities, and start owner-bound Tasks and Subscriptions.
Imperative work is Entity-owned and resolves ambient Resources from App scope. `UpdateCx` itself is
placement-agnostic and exposes no Window effect authority; work requiring Window scope is
placement-owned and derives that scope from current publication membership under ADR 0341.

`ComponentCx` may read environment and scoped Resources, record observations into the enclosing
attempt, bind handlers, and lower children. It cannot expose `Application`, raw element context,
renderer/platform objects, task spawning, persistent local state, arbitrary Entity mutation, or
an escape to `UpdateCx`.

ADR 0341 defines event-time capability contexts. No context dereferences to a general application
root or public host adapter.

### Rendering may fail without partial visibility

Ordinary signatures remain `-> impl IntoElement`. Fallible framework operations may return
`Result<T, AuthoringError>` as that opaque result. `Ok(T)` continues through the same lowering path;
`Err` records the first candidate error, stops further batch lowering, and publishes no partial
root. The current Window publication remains authoritative.

Required and optional Resource lookup remain distinct. Optional absence yields `Ok(None)`.
Required absence rejects the candidate and may record the code-free unsatisfied lookup interest
defined by ADRs 0335 and 0344. No default is invented and no failed candidate is promoted.

Framework transactionality covers candidate-owned placements, observations, handlers,
subscriptions, and element products. It does not roll back arbitrary interior mutation or external
side effects performed by user render code.

### Root and identity rules

`View::render` and `RenderOnce::render_once` return exactly one root. Siblings require an explicit
`Fragment`; structural children use fixed arity, dynamic collections use stable keys, and optional
or heterogeneous branches use the explicit combinators above.

Entity, placement, publication, Resource, node, element, boundary, and handler IDs remain distinct.
No implicit conversion lets element-local state, a cache root, retained node, or boundary become a
substitute for Entity identity.

```mermaid
flowchart LR
    E[Entity View state] -->|immutable render| A[Placement render attempt]
    C[RenderOnce component] -->|blanket IntoElement| A
    A --> F[Frame-local lowering]
    F --> S[Sealed candidate products]
    S --> P[Atomic Window publication]
    P --> R[Code-free retained UI]
```

## Supersession and Amendment

This ADR supersedes the authoring, Model/LocalState, View hook, observation, identity, app-driver,
and old frame/cache doctrines listed in its metadata. Their retained invariants live here or in
ADRs 0335, 0336, and 0338.

ADR 0341 defines owner-bound listeners and capability-scoped event contexts. ADRs 0342 and 0343
normatively refine advanced Elements and virtualization. ADR 0344 refines immutable rendering,
placement-owned attempts, automatic revision invalidation, and atomic Window publication.

This ADR amends ADR 0028 by requiring explicit Entity/Resource state and Fragment roots; ADR 0160
by removing a terminal `IntoUiElement` path; ADR 0165 by replacing cache-derived public identity
and manual notification; and ADR 0212 by keeping element identity separate from durable state.

## Consequences

### Positive

- One trait makes a stateless component directly composable.
- Dynamic state, ambient state, mounted occurrence, and frame product have distinct owners.
- Capability-bearing signatures make invalid lifecycle operations hard to express.
- Stateful children and weak ownership require no second Model API.
- One lowering path enforces frame and epoch rules.

### Costs

- Old facades, hooks, conversion helpers, host generics, examples, and consumers require breaking
  migration.
- Advanced elements follow stricter frame-local rules.
- The blanket reserves `IntoElement` for all downstream `RenderOnce` types.
- Fallible renders wrap their root in `Ok(...)`.

## Rejected Alternatives

- **Keep `RenderOnce` plus a derive:** adds ceremony and fails the direct no-derive call-site goal.
- **Keep `AppUi` or `LocalState` as convenience layers:** preserves competing state and context
  doctrines.
- **Make every value a Resource:** loses independent identity, weak ownership, and last-strong
  release.
- **Hide state in hooks or elements:** recreates an implicit Model store and gives stateless values
  hidden lifetimes.
- **Expose one universal mutable context:** defeats capability review and host isolation.
- **Teach boxed `AnyElement`:** discards static composition and promotes an escape hatch into the
  ordinary model.
- **Accept arbitrary iterators in `.children(...)`:** makes position an implicit identity for
  runtime-sized collections and silently moves focus, scroll, handlers, and placements on reorder.
- **Blanket `Option<T>: IntoElement`:** introduces an implicit zero-root element and conflicts with
  explicit Fragment/root semantics.

## Risks and Mitigations

| Risk | Mitigation |
| --- | --- |
| The small vocabulary hides advanced power. | Keep advanced APIs in focused modules and require ordinary composition to remain adapter-free. |
| Stateless components acquire hidden lifetime through helpers. | Keep `ComponentCx` identity-free and prove forbidden capabilities with compile-fail fixtures. |
| Coherence prevents a valid advanced type from composing. | Require each type to choose one lowering lane and test downstream direct implementations. |
| Failed rendering leaks partial state. | Lower into a detached candidate and publish only through ADR 0344's Window transaction. |
| Multiple placements conflate state and environment. | Record observations and placement-owned work against independent render attempts. |
| A dynamic collection accidentally uses ordinal identity. | Reject runtime-sized `.children(...)` at compile time and require keyed collections. |
| Conditional helpers erase author types. | Use sealed generic optional/either carriers and keep `AnyElement` advanced-only. |

## Required Evidence

Alignment requires reproducible evidence that:

1. A downstream `RenderOnce`-only type composes directly through `.child` and `.children`, lowers
   once, and requires no derive, ID, host generic, adapter, or raw context.
2. Framework primitives and a downstream direct `IntoElement` coexist with the blanket, while a
   dual implementation fails at compile time.
3. Multiple roots fail without `Fragment`, and a Fragment preserves all keyed roots.
4. `ComponentCx` cannot mutate Entities, start work, or recover broader authority.
5. Entity identity, weak release, reentry rejection, unwind restoration, and revision invalidation
   are deterministic.
6. A real listener update creates, stores, moves, and releases a child Entity through
   `UpdateCx::try_new_entity`; rejection returns the original value with zero runtime residue, and a
   child clone outlives its creator until its own final strong release or its Application/Extension
   lifetime domain closes.
7. Only `UpdateCx` can allocate directly; View, Component, read-only, and action contexts fail compile
   fixtures unless an action enters an exact checked Entity update first.
8. Fixed arrays/tuples compile through `.children`, runtime-sized unkeyed collections fail to
   compile, keyed head insertion and reorder preserve logical target identity plus eligible ADR 0344
   interaction continuity, and duplicate diagnostics include callsite, key fingerprint, and
   duplicate indexes. Deliberately colliding hashes for distinct canonical keys never alias across
   frames, and arbitrary custom `Hash` keys fail the ordinary authoring contract.
9. Optional and heterogeneous loading/error/content branches compile without `AnyElement`; absence
   publishes no phantom live product, Some-to-None and branch changes retire the old product, later
   siblings do not shift, and branch identities do not alias. Direct `Option<T>` root lowering
   remains unavailable.
10. Owned render results compile while results borrowing `self`, `ViewCx`, or `ComponentCx` fail
    under the pinned trait spelling; compiler-permitted narrower implementation captures preserve
    the same negative fixtures.
11. One Entity mounted in multiple Windows records independent placement Resources and work while
   sharing state identity.
12. Required Resource failure and nested component failure preserve the current Window head and
   never publish partial dependencies or handlers.
13. The taught `fret` facade exposes exactly the twelve control-plane nouns and no legacy parallel
   authoring doctrine.
