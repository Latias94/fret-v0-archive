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

Last amended: 2026-07-22

Decision owner: public authoring, Entity/View identity, and the sole element-lowering call-site
contract.

## Context

At contract freeze, Fret exposed several overlapping authoring and state models:

- kernel `Render`, `RenderOnce`, and `IntoElement` traits that require host generics, raw element
  contexts, or caller-provided element identity;
- superseded ecosystem view, context, child-conversion, and local-state paths;
- superseded app-owned state stores, raw globals, and hook-keyed state;
- low-level `AnyElement` construction that is often taught as ordinary component authoring.

That surface is wider than GPUI at the point where authors compose children, while still providing
weaker scope and lifetime guarantees. In particular, implementing the old nominal `RenderOnce`
trait was not sufficient to pass a component directly to `.child(...)` or `.children(...)`.

vNext replaces these doctrines rather than forwarding them. The goal is one small public language
for ordinary authors, one independently allocated identity primitive, one stateful render path, one
stateless render path, and one child-conversion contract.

This ADR freezes a target contract. U3 implements Entity identity and update; the current U8 slice
adds the production `View`, `ViewCx`, `RenderOnce`, `ComponentCx`, and blanket `IntoElement` path,
explicit Fragment roots, placement-local observations, a minimal Window publication owner, the
first owner-bound `ViewCx::listener` path with a fixed Window-scoped `UpdateCx`, and safe typed
placement-local source declaration through `ViewCx::subscribe`. Source declarations lower into the
same Window transaction and activate only after commit. Fallible View and Component renders may
propagate `AuthoringError` with `?` through a transparent `Result` output instead of unwrapping a
framework failure or panicking. `UpdateCx::task` and `UpdateCx::task_local` now cover the sendable
and foreground `!Send` Entity-owned Task lanes. `UpdateCx::subscribe` covers Entity-owned typed
sources through the same sealed Source activation/receiver/receipt protocol used by Window sources;
bounded event delivery, owner/origin validation, typed decode, callback re-entry, and unregister
acknowledgement are runtime obligations. One process-lifetime dispatcher/spawner pair is bound during
Application construction, with reservation before registration and bounded delivery independent of
Window placement. The taught handle is the non-generic `Task`, so one Entity can retain
heterogeneous work in `Vec<Task>`. `SourceCodec` fixes a globally canonical decoder at each
`(kind, schema)` pair; the framework derives its descriptor from that contract plus instance
registration data. A changed payload representation or event interpretation must use a different
kind or schema, never only a different Rust adapter type.
`fret::sources::byte_channel` is the first portable safe Entity source, so ordinary code can receive
bounded external bytes without implementing the unsafe adapter protocol. The runtime retains bounded
source failure facts for live and retired sources without retaining payloads or canonical config.
`Application::poll_async_work` now returns a bounded `AsyncWorkPoll` rather than hiding unbounded
tail work behind a runtime wake. The current production native and web `fret-launch` runners consume
that result once per event-loop turn opened by `new_events` and request one coalesced proxy wake only
for `Yielded`; their bounded effect loops cannot spend a second runtime budget in the same turn. The
native runner also retains yielded intent and selects `ControlFlow::Poll` until a later turn consumes
it, so Winit's documented best-effort Windows wake cannot strand the remaining budget. Web retains
the same intent, queues a redraw, and selects `ControlFlow::Poll` because a local proxy wake can be
consumed inside the current Winit Web event batch without opening another turn. There is no safe
late-install or execution-port getter, and raw tickets, ingress, permits, or Application
registration/invocation methods are not a downstream authoring surface. Final target-host
composition, complete source families/event ingress, retention, old facade and consumer removal,
and final author-journey evidence remain open.
Implementation evidence is tracked separately in
`IMPLEMENTATION_ALIGNMENT.md`.

## Decision

### 1. Freeze the taught control-plane vocabulary

The ordinary public language is limited to these twelve control-plane nouns:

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

This is a teaching and control-plane budget, not a claim that the entire public API contains only
twelve Rust types. IDs, weak handles, fragments, style builders, events, actions,
capability-scoped handler contexts, backend/renderer contracts, low-level `Element` machinery, and
diagnostics types remain available through focused modules or advanced imports. ADR 0341 forbids
an action/application host trait or adapter as one of those advanced surfaces.

The unsafe `fret_runtime::subscription::source` activation protocol is one such namespaced advanced
surface, not a thirteenth ordinary noun. It supplies the shared sealed descriptor, activation,
receiver, and receipt vocabulary for Entity-owned and placement-owned sources; the
`fret_ui::window_subscription` module only exposes the Window-specific adapter wrapper. Ordinary
View and Entity authors consume safe source values through `ViewCx::subscribe` or
`UpdateCx::subscribe`; they cannot obtain a raw receiver, ticket, ingress, driver permit, source ID,
placement, scope, origin, or publication coordinate.

Pre-vNext state, extension, facade, host-generic authoring, and app-driver assembly families are not
parallel vNext doctrines. They are removed after their consumers migrate.

### 2. Make `Entity<T>` the sole dynamic value identity

`Entity<T>` is the only independently allocated, identity-bearing mutable value handle in the
ordinary state model.

It has all of the following semantics:

- a stable, generational `EntityId` inside one process epoch;
- cheap typed strong handles and a typed weak form;
- deterministic last-strong-release and stale weak-upgrade failure;
- per-Entity observation and revision tracking;
- main-thread mutation through `UpdateCx<T>` rather than exposing a store lease;
- deterministic same-Entity reentrant-update failure in every build profile;
- unwind-safe restoration of runtime invariants before a panic resumes;
- owner and `CodeEpoch` attribution under ADR 0336.

Dropping the last strong handle during an update cannot expose a half-removed entry. The runtime
finishes or unwinds the active update, commits or discards it according to the update contract, and
then performs final release exactly once.

`TypeId` may accelerate typed lookup inside one loaded epoch. It is not Entity identity and cannot
appear in persisted state, diagnostics correlation keys intended to survive a rebuild, wire data,
or cross-epoch matching.

No typed `Entity<T>` value or user destructor crosses a `CodeEpoch`. A structural epoch rebuild
recreates Entities and restores only explicitly allowed code-free Resource and interaction data.

### 3. Make `View` the stateful render contract for `Entity<V>`

A stateful UI object stores its identity-local state and child Entity handles in `V` and implements
`View`. The runtime renders it only through an `Entity<V>`.

The contract is equivalent to:

```rust,ignore
pub trait View: 'static {
    fn render(&self, cx: &mut ViewCx<Self>)
        -> impl IntoElement + use<Self>;
}
```

The exact lifetime spelling may evolve while preserving these requirements:

- the render result is one owned `IntoElement` root;
- the result does not borrow `ViewCx` beyond the call;
- `Entity<V>` itself is valid child input and lowers through the same `IntoElement` path;
- rendering records Entity and Resource dependencies against the current placement attempt;
- callbacks do not capture a mutable view reference; they resolve a generational handler and later
  receive `UpdateCx<V>`;
- `ViewCx::listener` binds the current Entity owner and lowers the ordinary
  `|view, event, cx|` form, so authors do not capture their own Entity or WeakEntity and manually
  reopen it;
- a stable-keyed Window subscription is declared through `ViewCx` and reconciled against the
  current placement; rendering records desired work but never registers an external source;
- identity-local persistent state lives in `V`, not in element-local `Any` or a hidden hook store;
- independently owned stateful children are explicit `Entity<ChildView>` fields or values.

One Entity-backed View may be mounted simultaneously in multiple placements, including different
Windows. Each placement resolves and records Window-scoped Resource dependencies independently
while sharing the Entity's normal state identity. Moving or removing one placement does not mutate
the Entity or another placement. Each placement has an internal child lifetime owner so retirement
can close placement-local work without closing the Entity or another Window occurrence. An epoch
rebuild is different: the old typed Entity and every placement owner are destroyed and a new epoch
reconstructs the View.

### 4. Make `RenderOnce` the stateless component contract

Reusable stateless components implement only `RenderOnce`:

```rust,ignore
pub trait RenderOnce: Sized + 'static {
    fn render_once(self, cx: &mut ComponentCx<'_>)
        -> impl IntoElement + use<Self>;
}
```

Rust 2024 return-position `impl Trait` otherwise permits the opaque result to capture the context
borrow. The vNext trait uses precise capture (`+ use<Self>`, or the semantically equivalent stable
spelling required by the pinned toolchain) so the framework may immediately convert and lower the
result without retaining a borrow of `ComponentCx`.

`RenderOnce` consumes its value and lowers exactly once. It gives the component no independently
allocated identity, no persistent local state, and no caller-supplied element ID.

### 5. Reserve the literal blanket `IntoElement` lowering

The framework reserves this blanket implementation in substance:

```rust,ignore
impl<T> IntoElement for T
where
    T: RenderOnce,
{
    type Element = RenderOnceElement<T>;

    fn into_element(self) -> Self::Element {
        RenderOnceElement::new(self)
    }
}
```

`RenderOnceElement<T>` is a hidden frame-local carrier. It invokes `render_once` at lowering time,
converts the returned value through the same `IntoElement` contract, and then ceases to exist before
the frame safe point defined by ADR 0336.

This yields the required call-site contract:

```rust,ignore
container()
    .child(Badge::new("direct"))
    .children(items.map(Badge::new))
```

No derive, host generic, element ID, context argument, user adapter trait, or explicit conversion is
allowed at these call sites.

The production-backed Rust 1.92 authoring fixture proves that this literal blanket can coexist
with:

- framework primitives that implement `IntoElement` directly;
- a downstream advanced type that implements `IntoElement` directly but not `RenderOnce`;
- direct `.child(...)` and `.children(...)` composition of a downstream RenderOnce-only type.

A type cannot intentionally implement both `RenderOnce` and `IntoElement`; Rust rejects that overlap
with E0119. This is desirable because a type must choose stateless component lowering or an advanced
element conversion, not both.

The original U1 standalone coherence model was retired in U8 after
`tools/test_vnext_authoring.py` began compiling these cases against the real `fret-ui`
implementation. Because the literal blanket is now proven on the pinned toolchain and production
contract, the previously considered invisible carrier fallback is not selected. A future change
that removes the blanket requires a superseding ADR and must preserve the exact no-derive call-site
corpus.

### 6. Keep advanced `Element` support as a frame-local escape hatch

Low-level primitives and specialized integrations may implement the advanced `Element` and
`IntoElement` lane directly. That lane may expose layout, prepaint, paint, semantics, or renderer
mechanisms through focused advanced modules, but it is not a second component doctrine.

`Element::lower` writes into a caller-owned `ElementOutput` sink. A downstream advanced element
must call `ElementOutput::emit` exactly once; a second emission aborts the detached candidate, and
an omitted emission is also an authoring error. Only the framework's explicit `Fragment` lowering
can open multi-root output. This avoids one temporary heap allocation per lowered node without
turning a raw `Vec<AnyElement>` into a multi-root escape hatch. Third-party parent-element families
use the supported `authoring::children::{Children, Empty, ...}` namespace rather than types labeled
private or hidden while appearing in the public `ParentElement` signature.

Advanced element values are frame-local and hold an epoch lease if their implementation can execute
patch-domain code. They must be lowered or dropped, and the frame arena must be cleared, before a
live-code safe point. Mounted and cached products retain only code-free data and generational IDs
under ADR 0336.

ADR 0342 freezes the detailed advanced lane: associated layout/prepaint state stays in the counted
frame arena, Canvas transfers one typed prepaint value into one paint call, and retained nodes use
sealed static kernel dispatch rather than `Widget`, `ManagedSurface`, vtables, or `Any` state. ADR
0343 applies the same rule to virtualization: a row builder executes only during `View::render` and
normal lowering; an independently hot list is an explicit child Entity, not a hidden retained
factory owned by a stateless component.

### 7. Give contexts capability-specific authority

`ViewCx<V>` may:

- read the current View and its render transaction metadata;
- read scoped Resources while recording the resolved slot and revision;
- compose child Entities and elements;
- create pending owner/epoch handler reservations for the current Window candidate;
- declare stable-keyed placement-local Window subscriptions for publication reconciliation;
- expose read-only environment and frame inputs required for authoring.

It does not provide unstructured mutable application access. Mutation happens later through
`UpdateCx<V>`. ADR 0341 owns the listener binding and the concrete capability-scoped contexts used
by specialized UI handlers; neither lane can escape to `Application`, `Model`, or a public host
adapter.

`UpdateCx<T>` may:

- mutate the current Entity through one checked update transaction;
- read or mutate Resources through their scoped APIs;
- rely on successful Entity/Resource revisions to invalidate current placement dependencies
  automatically;
- start owner-bound `Task` or `Subscription` work;
- request runtime/window effects through portable ports;
- create or update explicitly owned child Entities where the owning API permits it.

Task or Subscription work started imperatively from `UpdateCx<T>` is Entity-owned by default. It
survives ordinary placement movement and must be retained explicitly by the Entity until completion
or cancellation; there is no detach operation. This is distinct from a `ViewCx` Window subscription
declaration. The latter is framework-owned, keyed within one placement, activated only after its
Window head commits, and closed when that placement/key leaves current publication membership.
Neither API accepts an author-supplied owner, scope, placement, or publication ID.
Callback-delivered work returns the non-generic lifecycle handle `Task`; the future output type is
consumed by the completion callback and must not make heterogeneous handles impossible to retain in
one collection. A separately named advanced join contract may be generic if one is introduced.
An Entity may have zero, one, or multiple Window placements, so Entity-owned asynchronous
completion and event callbacks resolve Resources from the App scope. They never retain or guess the
Window scope that happened to initiate the work. Code that requires Window-scoped Resource
resolution must use a placement-owned `ViewCx` listener or source declaration, whose callback scope
is derived from current publication membership.
Source adapters receive only the sealed activation capability needed to bind one exact runtime
registration. Raw `SubscriptionTicket`/`SubscriptionIngress` values and raw Application
registration or invocation methods remain crate-private or test-only; they are mechanism fixtures,
not an alternate safe authoring path.

`ComponentCx` is intentionally smaller. It may:

- read environment values and scoped Resources;
- record every Resource read against the enclosing Entity/View render transaction;
- lower event closures into stable owner/epoch handler IDs;
- compose and lower child elements.

It cannot expose mutable application access, raw `ElementContext`, renderer or platform objects,
task spawning, persistent local state, arbitrary Entity reads or mutation, or an escape to
`UpdateCx`.

Nested RenderOnce components aggregate their Resource observations into the same enclosing
placement attempt. A stateless component never gains a hidden observation identity.

#### Fallible render output

The ordinary signatures remain `-> impl IntoElement`. A render that performs a fallible framework
operation may let the opaque return type be `Result<T, AuthoringError>`:

```rust,ignore
fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
    let counter = cx.read_resource(COUNTER, |counter| counter.value)?;
    Ok(counter_label(counter))
}
```

`Result<T, AuthoringError>` lowers through a hidden frame-local carrier. `Ok(T)` continues through
the sole `IntoElement` path. `Err(error)` records the first candidate error and emits no partial
root. Child accumulators stop lowering and stop consuming batch iterators after that first error;
detached preparation fails, the current Window publication stays authoritative, and no default
Resource value is invented. The same envelope works for nested `RenderOnce` output, so a component
failure reaches the enclosing View transaction.

Only a committed publication owns live dependency interests. A required Resource observation that
fails before candidate commit does not attach a missing-resource dependency to the current head.
After the provider appears, the current U8 recovery contract is an explicit new publication
attempt; any code-free automatic retry interest is a U9 scheduling decision. Transactional abort
covers Fret-owned placements, render attempts, handlers, subscriptions, and detached element
products. It does not roll back arbitrary interior mutations or other side effects performed by
user render code, and a user panic still unwinds through the existing draft guard rather than
becoming `AuthoringError`.

Simple infallible renders still return an element directly. `AuthoringError` stays in the focused
`authoring` namespace and the hidden carrier is not a thirteenth taught control-plane noun. Required
and optional Resource lookup remain distinct: optional absence is `Ok(None)`, while runtime,
scope, type, ownership, and required-absence failures propagate through `Err`.

### 8. Require exactly one root

`View::render` and `RenderOnce::render_once` each return one value implementing `IntoElement`.
Tuples or collections are not silently truncated or implicitly treated as multiple roots.

Authors who need siblings use an explicit `Fragment` element. Fragment children participate in the
normal key and identity rules; dynamic collections require stable keys. Omitting the Fragment is a
compile error.

### 9. Separate durable state identity from element identity

`EntityId`, `RenderConsumerId`, `WindowPublicationId`, `ResourceId`, `GlobalElementId`, `NodeId`,
`ViewId`, `BoundaryId`, and handler IDs solve different problems:

- Entity IDs identify independently owned mutable values.
- Render consumer IDs identify mounted View placements; Window publication IDs identify complete
  visible Window generations under ADR 0344.
- Resource IDs identify scoped ambient/shared slots under ADR 0335.
- element/node/view-boundary IDs identify ephemeral authoring paths, mounted placements, retained
  mechanisms, or frame products.
- handler IDs are generational indirections into owner/epoch registries under ADR 0336.

No implicit conversion makes these identities interchangeable. In particular, element-local state,
cache-root identity, a retained Node, or a ViewBoundary cannot become a hidden substitute for
Entity state.

## GPUI Comparison

Fret adopts GPUI's dense `IntoElement` child pipeline, typed Entity/View relationship, stateless
RenderOnce concept, and frame-local advanced Element machinery.

Fret deliberately differs in five places:

- RenderOnce-only components need no derive because the literal blanket is reserved by the
  framework.
- ambient state is scoped Resource state rather than unrestricted TypeId globals.
- contexts expose bounded capabilities rather than a general mutable application root; ADR 0341
  freezes their concrete event-time family and the owner-bound `ViewCx::listener` path.
- retained callbacks and frame products obey explicit owner/epoch and code-free rules so live-code
  safety is testable.
- GPUI's required Global accessor panics when a value is absent; Fret render-time Resource failures
  can instead propagate as `AuthoringError`, aborting only the detached candidate while preserving
  the current Window publication.

The comparison target is the pinned Zed checkout recorded in `docs/repo-ref.md`, not moving
upstream `main`.

## Supersession and Amendment

This ADR supersedes the authoring, Model/LocalState, View hook, observation, identity, app-driver,
and old frame/cache doctrines listed in its metadata. Their still-valid invariants are carried
forward here or in ADRs 0335, 0336, and 0338; their old public nouns remain historical only.

ADR 0341 amends this ADR by freezing how `ViewCx::listener` enters one checked `UpdateCx<V>` and by
moving specialized event-time authority into concrete, non-host handler contexts.

ADRs 0342 and 0343 are normative detailed follow-ons for the advanced Element and virtual-list
portions of this contract. They preserve this ADR as the primary public-authoring and lowering owner:
frame-local escape hatches may produce sealed products, but neither a retained node nor a HandlerId
may become a second component-rendering entry point.

ADR 0344 amends the rendering details: Entity is state identity, each mounted occurrence has an
independent placement identity, `View::render` receives `&self`, nested reads belong to that
placement's attempt, successful updates invalidate by revision without manual notify, and the
complete Window candidate becomes visible through one publication head.

It amends:

- ADR 0028: per-frame element rebuilding and stable keys remain; persistent user state moves only
  through Entity or Resource, and multiple roots require Fragment.
- ADR 0160: builders decorate or construct values but cannot define a second child conversion or
  terminal `IntoUiElement` path.
- ADR 0165: Entity-backed state identity replaces cache-root/Node-derived public view identity;
  placement-level dependency products and automatic revision invalidation replace manual notify.
- ADR 0212: element identity remains useful for paths, slots, and diagnostics but is not durable
  dynamic state identity.

## Consequences

### Positive

- A stateless component is directly composable after implementing one trait.
- Dynamic state and scoped ambient state have distinct, teachable owners.
- Context signatures expose authority and make invalid lifecycle operations difficult to express.
- Stateful children, weak ownership, teardown, and observation are available without teaching a
  separate Model API.
- The lowering path can enforce owner/epoch and frame-local lifetime rules in one place.

### Costs

- The current app facade, hook state, conversion helpers, host generics, and many examples must be
  rewritten rather than aliased.
- Entity/View and Resource observation need new runtime storage before this surface can be taught.
- Advanced custom elements must respect a stricter frame-local and epoch-lease contract.
- Rust coherence reserves `IntoElement` for all downstream RenderOnce types; dual implementations
  are intentionally impossible.
- A fallible render wraps its final root in `Ok(...)`; infallible renders pay no result ceremony.

## Rejected Alternatives

- **Keep RenderOnce plus a derive:** rejects the direct no-derive call-site requirement and repeats
  GPUI ceremony that Fret can avoid.
- **Keep AppUi/LocalState as a convenience layer:** preserves two state and context doctrines and
  makes the old architecture permanent.
- **Make every state value a Resource:** loses independent strong/weak ownership and last-owner
  release for dynamic editor objects.
- **Hide all state inside View hooks:** recreates a private Model store without explicit identity.
- **Allow ComponentCx to mutate or spawn:** gives a stateless value a hidden lifetime and defeats
  capability-specific contexts.
- **Implicitly accept multiple roots:** makes identity and ordering ambiguous and risks silent child
  loss.
- **Use a universal boxed AnyElement as the taught return type:** discards static composition and
  turns the low-level escape hatch into the ordinary model.

## Required Evidence and Gates

The historical U1 standalone fixture proved Rust language feasibility before production code
existed. The ongoing contract gate now compiles and executes the real `fret-ui` implementation:

```bash
python3 tools/test_vnext_authoring.py
```

The production-backed fixture proves:

- a downstream RenderOnce-only `Badge` composes through `.child` and `.children` and lowers once;
- framework primitives and a downstream advanced `IntoElement` coexist with the blanket;
- a type that implements both lanes fails with E0119;
- a multi-root View tuple fails to compile while an explicit Fragment preserves every root;
- `ComponentCx` cannot read an Entity or recover broader runtime authority;
- ordinary code cannot late-install Application execution ports after construction;
- View and nested Component Resource reads use `?`; missing required Resources return a structured
  authoring error without replacing the current Window publication;
- no derive, host generic, ID, raw context, or user adapter appears at the component call site.

The contract is `Partially aligned`. Current evidence is:

- `crates/fret-runtime/src/application.rs` (`Application::new_entity`, owner-bound typed-state
  registration, and changed-Entity collection);
- `crates/fret-runtime/src/entity.rs` (`Entity`, `WeakEntity`, fixed-scope `UpdateCx` Entity/Resource
  operations, sendable and local Entity-owned Task authoring, Entity-owned `UpdateCx::subscribe`,
  and the generational store);
- `crates/fret-runtime/src/{application,execution,task}.rs` and
  `crates/fret-runtime/src/application/entity_task.rs`,
  `crates/fret-runtime/src/task/entity_completion.rs`, and
  `crates/fret-runtime/tests/entity_task_authoring.rs` (construction-bound process-lifetime
  execution ports, non-generic `Task` lifecycle handles, reservation-first driver submission, typed
  main-thread completion, `CompletionPending` delivery state, cancellation and owner fencing,
  admission-reserved bounded batches without registry scans, an explicit bounded `AsyncWorkPoll`,
  Busy-Entity retry/fairness, panic isolation, and runtime-thread output destruction);
- `crates/fret-runtime/src/application/entity_subscription.rs`,
  `crates/fret-runtime/src/subscription/source/{byte_channel,diagnostics,event_queue}.rs`, and
  `crates/fret-runtime/src/subscription/source.rs` (type-level Source codec identity, Entity-owned
  Source activation, the safe bounded byte-channel family, exact owner/origin and receipt
  validation, bounded per-source/global event delivery, typed decode, live/recent bounded failure
  diagnostics, Busy-Entity deferral/fairness, and main-thread `UpdateCx` callback re-entry);
- `crates/fret-runtime/tests/entity_lifecycle.rs` and
  `crates/fret-runtime/tests/application_lifecycle.rs` (identity, weak/release, reentry, unwind,
  revision/change reporting, teardown, wrong-application, and destructor-panic outcomes);
- `crates/fret-ui/src/{authoring,component,view,window_subscription}.rs` (the literal RenderOnce blanket, one
  `IntoElement` child contract, allocation-free direct output sinking, the supported advanced
  parent-child namespace, Entity-backed View lowering, capability-scoped render contexts, explicit
  Fragment roots, frame-local typed carriers, safe typed source declaration, and the namespaced
  unsafe target-adapter protocol);
- `crates/fret-ui/src/elements/runtime.rs` and
  `crates/fret-ui/src/declarative/tests/element_state_lifecycle.rs` (deletion of implicit lag-frame
  resurrection, deterministic destruction after one completely unrendered frame, and explicit
  view-cache touch as the only temporary reuse path while typed element state is migrated);
- `crates/fret-runtime/src/window_publication.rs`,
  `crates/fret-runtime/src/window_publication/{handler_binding,integration,store}.rs`,
  `crates/fret-runtime/src/window_publication/subscription_binding/`, and
  `crates/fret-runtime/src/resource/{application,dependency}.rs` (mounted placement/render-attempt
  identity, inactive owner/epoch listener installation, immutable handler membership,
  current-head invocation, publication-scoped Entity/Resource observations, stable-key Window
  Subscription reconciliation, shared Entity/Window Source activation and receipt validation,
  exact target wake, mixed send/local executor reservation, activation, and retirement);
- `crates/fret-ui/src/{publication,authoring/handler,authoring/pressable}.rs` (detached candidate
  lowering, typed listener and source collection, code-free activation advertisements, combined
  prepare/publish/complete, explicit committed-publication reporting when source activation
  requires restart, and the runtime-owned Window publication head integration);
- `ecosystem/fret-ui-primitives/src/{aspect_ratio,visually_hidden}.rs` and
  `ecosystem/fret-ui-primitives/tests/render_once_publication.rs` (production stateless components
  that retain typed children, implement only `RenderOnce`, and publish through the same Window
  lowering path without erased elements, raw context access, conversion macros, or the frozen
  component-policy package);
- `crates/fret-ui/tests/{render_once_into_element,view_authoring,fragment_roots,
  component_resource_observation,window_ui_publication,view_listener_publication,
  view_subscription_publication,view_task_publication,view_tearout}.rs` and
  crate-internal `crates/fret-runtime/src/window_publication/tests/` plus
  `crates/fret-runtime/tests/{view_publication,window_handler_publication}.rs` (direct child
  lowering, independent placements, Fragment behavior, nested observations, invalidation, runtime
  and composed-UI tear-out, placement lifetime owners, mergeable parent/child closure, pollable
  Window retirement, listener/source reachability, callback-generation replacement, scope
  derivation, fallible View/nested-Component Resource propagation with current-head preservation,
  first-error batch stop, partial-candidate placement reclamation, explicit retry after initial
  Resource absence, stable source order, batch-tail cleanup, unbound-Window cleanup, stale
  rejection, and publication failure/retirement behavior);
- `crates/fret-runtime/src/subscription/source/window_inbox.rs` and
  `crates/fret-host-winit/src/window_sources/focus.rs`,
  `crates/fret-host-web/src/document_visibility/`, and `ecosystem/fret-executor/src/lib.rs` (narrow
  safe target source values, Send/Local registration fences, exact descriptor identity, and the
  production wasm executor lane; browser tests are linked but not executed on the current host);
- `crates/fret-runtime/tests/{entity_task_authoring,entity_subscription_authoring}.rs`,
  `tools/test_vnext_authoring.py`, and `tools/fixtures/vnext-authoring/` (sendable/local Task and
  Entity Subscription authoring, bounded delivery and failure fencing, positive downstream mount,
  fallible Resource render, listener invocation, and compile-fail capability, overlap, multiple-root,
  move-only listener, transaction-serialization, no-late-execution-install, and no-raw-ticket/
  ingress/Application-registration contracts);
- `crates/fret-launch/src/runner/common/async_work.rs`, the native/web runner effect loops and
  `new_events` entry points, native/web control-flow fallbacks, and
  `tools/vnext_async_lifecycle/` (one bounded runtime poll per event-loop turn, one coalesced
  follow-up for `Yielded`, durable target repoll intent, Web redraw scheduling, and a source-contract
  gate that rejects missing, conditional, misbound, deferred, duplicated, or aliased runner edges);
- `ecosystem/fret/src/lib.rs` and `tools/test_vnext_facade_authoring.py` (positive re-export of the
  twelve control-plane nouns plus namespaced `AuthoringError`, composition helpers, and safe Source
  values through the `fret` package while the old consumer surface remains a migration-only lane);
- `tools/vnext/author_scorecard/`, `tools/check_vnext_author_scorecard.py`, and
  `tools/fixtures/vnext-author-scorecard/` (a pinned, AST-based U8 comparison of stateless child,
  stateful child, and owned-work authoring against adapted GPUI reference call sites; the corpus,
  raw GPUI evidence manifest, and zero-allowance policy are frozen in the checker, so a positive
  Fret ceremony delta cannot be approved by editing only the TOML; this is not a substitute for the
  later native/web and first-hour author journeys).

Full alignment still requires:

- migration of pointer, keyboard, accessibility, and other production event ingress onto the
  publication-gated listener path, including the specialized context/result contracts in ADR 0341;
- completion of production source families beyond the narrow native-focus and web-document-
  visibility adapter tracers, and further safe families beyond the portable byte channel, without
  widening the ordinary authoring vocabulary;
- final U13/U19 native/web host composition and join tests after the current `fret-launch` runners
  are replaced; the current production runners already consume the bounded poll result;
- U10 structural epoch rebuild that recreates typed Entities from only explicit code-free state;
- complete Window publication of handlers, semantics, focus/dispatch/cache/virtual/query products
  and U9's code-free retention proof;
- migration and deletion of the superseded authoring, state, host, and facade documentation rather
  than a supported dual authoring product;
- migration of the remaining production components/recipes and first-hour authoring through the
  final facade; the first final-owner `fret-ui-primitives` implementations are already live;
- first-hour, stateful-child, workspace, data-table, and editor-binding authoring probes;
- expansion of the pinned GPUI scorecard beyond its U8 stateless/stateful/owned-work corpus to
  native/web startup, first-hour, workspace, data-table, and editor-binding probes, with every
  additional Fret ceremony tied to a named guarantee.

## Reference Evidence

- Fret current traits: `crates/fret-ui/src/element.rs`
- Fret current app authoring: `ecosystem/fret/src/view.rs`
- GPUI element and RenderOnce contracts: `repo-ref/zed/crates/gpui/src/element.rs`
- GPUI Entity/View lowering: `repo-ref/zed/crates/gpui/src/view.rs`
- GPUI derive implementation: `repo-ref/zed/crates/gpui_macros/src/derive_into_element.rs`
- Pinned SHA policy: `docs/repo-ref.md`
