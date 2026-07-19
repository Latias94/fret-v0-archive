# ADR 0341: Capability-Scoped UI Handler Contexts and Owner-Bound Listeners

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "not-implemented",
  "vnext_contract_domains": [
    "ui-handler-contexts"
  ],
  "supersedes": [],
  "amends": [
    "0334",
    "0336",
    "0338"
  ],
  "amended_by": [
    "0344"
  ]
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Not implemented

Date: 2026-07-15

Last amended: 2026-07-19

Decision owner: UI handler context authority, owner-bound View listeners, typed UI invocation,
handler signature validation, and the callback-code/retained-product boundary.

## Context

Before U7, Fret stored UI callbacks as `Arc<dyn Fn(...)>` values whose first argument was one of a
public family of object-safe host traits:

- `UiActionHost`;
- `UiFocusActionHost`;
- `UiDragActionHost`;
- `UiPointerActionHost`;
- `UiCommandAvailabilityActionHost`.

Those traits and `UiActionHostAdapter` have now been deleted. U8 provides one owner-bound,
publication-gated activation-listener path, while `crates/fret-ui/src/action/` and related legacy
bindings still own callback-bearing `Arc` values and pending `Any` payload paths. This removes the
replaceable host boundary and proves the target registry/publication mechanism for one path, but the
remaining event families do not yet satisfy owner/epoch registration, publication membership, or
code-free retention.

This causes four structural problems:

1. The callback API teaches a framework implementation seam instead of an application-authoring
   context.
2. `models_mut()` keeps the retired Model doctrine alive and makes owner attribution optional.
3. Closures and typed payloads can drift into retained UI products despite ADR 0336.
4. Ordinary View callbacks require manual Entity or WeakEntity capture and update boilerplate,
   while the framework already knows the current View owner.

GPUI demonstrates the ergonomic value of a context-bound `listener` that re-enters the current
Entity. Fret adopts that authoring outcome, but does not adopt a general mutable application root.
Fret's live-code and code-free-retention contracts require a narrower boundary: executable code
lives in an owner/epoch registry, retained UI products carry IDs, and each invocation receives only
the authority required by its handler kind.

This ADR freezes the final contract. It is not a compatibility layer over the current host traits.

## Decision

### 1. Use one validated invocation boundary, not a host object

Every UI callback follows one sequence:

```text
retained HandlerId + code-free binding metadata
-> UI coordinate and advertised-binding validation
-> owner generation, CodeEpoch, registry generation, route, kind, and signature validation
-> frame-local owned invocation message
-> one concrete capability-scoped context
-> callback execution
-> typed result and semantic request commit
-> invocation message, context, and output destruction before return
```

Validation that can fail happens before context construction and before user code executes. A stale
owner, epoch, slot, target, binding, handler kind, or signature fails closed with a typed outcome
and structured diagnostics. Dispatch never searches a retained subtree for replacement code and
never falls back to an embedded callback.

There is no public action host object. All `Ui*ActionHost` traits, `UiActionHostExt`,
`UiActionHostAdapter`, and equivalent compatibility aliases are deleted. Downstream crates cannot
implement an action capability surface or construct a fake context.

### 2. Freeze a concrete context family

`fret-ui` owns these concrete event-time context types:

| Context | Intended handler | Authority |
| --- | --- | --- |
| `ActionCx<'a>` | activation, hover, timer completion, command, and ordinary UI actions | Checked Entity read/update, scoped Resource read, and common semantic UI requests. |
| `FocusActionCx<'a>` | keyboard, focus handoff, focused command, and focus-aware activation | `ActionCx` authority plus semantic focus operations. |
| `DragActionCx<'a>` | active internal drag callbacks | `ActionCx` authority plus code-free drag observation and drag state transitions. |
| `PointerActionCx<'a>` | pointer down/move/up/cancel, wheel, pinch, and pointer-region callbacks | `ActionCx` authority plus focus, bounds, capture, cursor, typed invalidation, and drag initiation. |
| `CommandAvailabilityActionCx<'a>` | command enablement queries | Read-only Entity, Resource, focus, input, and target snapshots; typed availability output only. |
| `ExternalDragActionCx<'a>` | normalized external drag enter/move/leave/drop callbacks | `ActionCx` authority plus code-free external-drag negotiation operations. |
| `TextInputQueryCx<'a>` | platform text and geometry queries | Read-only Entity, Resource, text, geometry, selection, and composition snapshots; typed query output only. |
| `TextInputEditCx<'a>` | text replacement, marked-text, selection, and IME edit callbacks | Checked owner-bound Entity update plus the narrow text-edit protocol and typed edit outcome. |

The split between `TextInputQueryCx` and `TextInputEditCx` is mandatory. A platform query cannot
receive a mutable context merely because query and edit requests originate from the same service.

These types may appear in focused public handler APIs, but they are not added to the ordinary
control-plane noun budget in ADR 0334. The ordinary View path uses `ViewCx::listener` and
`UpdateCx<V>`; direct context handlers are specialized or advanced APIs.

### 3. Make authority structural and non-extensible

Every context has private fields and a `pub(crate)` constructor. It is tied to the synchronous
dispatch lifetime and is statically non-`Send`, non-`Sync`, and non-`'static`. It cannot be moved
into a Task, callback, retained node, or queue.

Specialized contexts expose inherent methods. Shared implementation may use a private `ActionCore`
or private sealed helpers, but the public API has no capability supertrait, blanket extension trait,
`Deref`, or downcast path. In particular, no context provides:

- `Deref`, `AsRef`, or `AsMut` to `Application`;
- `app()` or `app_mut()`;
- `models()` or `models_mut()`;
- `push_effect()` or access to a raw effect queue;
- a public constructor or a downstream implementation hook.

Duplicating a small set of inherent method names across concrete contexts is intentional. The
visible type signature is the authority boundary; public trait inheritance would recreate a host
abstraction and make accidental capability growth contagious.

### 4. Keep common mutable action operations semantic

Mutable action contexts expose a closed common surface equivalent to:

- `window()` and `target()` identity access;
- closure-scoped read of a typed `Entity<T>`;
- checked update of a typed `Entity<T>`, where the update closure receives `UpdateCx<T>`;
- closure-scoped read of a Resource resolved from the invocation's owner/window scope;
- explicit redraw and animation-frame scheduling requests;
- semantic timer, clipboard, command, typed action, share, and open-URL operations.

The exact request and outcome types are owned by their runtime/platform contracts. A handler does
not manufacture an `Effect`. Context methods append sealed requests to a frame-local typed output
accumulator; the dispatcher validates and commits them at its defined phase. This keeps queue
origin attribution, reentrancy, diagnostics, and late-result rejection uniform.

Direct Resource mutation, Entity creation, and Task/Subscription creation are not common context
capabilities. When an owner-bound `UpdateCx<T>` explicitly permits one of those operations, the
handler enters it through the checked Entity update instead of receiving broader application
authority.

There is no generic transient key/value event store in the public context. A mechanism that needs a
one-shot signal defines a named, typed semantic request or stores durable state in its owner Entity.

### 5. Make `ViewCx::listener` the ordinary authoring path

`ViewCx<V>::listener` binds the current `Entity<V>`, owner generation, CodeEpoch, and typed handler
signature while rendering. Its taught call site is:

```rust,ignore
button().on_activate(cx.listener(|view, event, _cx| {
    view.count += event.delta;
}))
```

The final `cx` is `&mut UpdateCx<V>`. The event and return type are determined by the receiving
handler API. The author does not capture `Entity<V>` or `WeakEntity<V>`, upgrade it, or call a
general `update_entity` method.

Rendering creates a pending owner/epoch handler reservation in the detached Window candidate. ADR
0344 preparation installs it in an inactive registry segment, and the single Window head swap makes
the handler and advertised binding reachable together. On invocation after publication, the
listener:

1. validates its HandlerId, owner, epoch, current Window publication membership, target, kind, and
   signature;
2. opens exactly one checked update transaction for the bound Entity;
3. calls the listener as `|view, event, update_cx|`;
4. commits one Entity revision with automatic placement invalidation plus the typed handler result
   and semantic request output;
5. restores runtime invariants before propagating a panic.

Each reservation receives an opaque publication-local handler-site coordinate from a counter shared
by every render attempt in the detached candidate. The render-time UI advertisement and the
preparation-only `PreparedWindowHandlerBinding` carry that coordinate. Runtime installation is
canonicalized by site, sealing joins advertisements and bindings by exact identity, and sealing
strips the coordinate before publication; retained `WindowHandlerBinding` values and retained UI
products do not carry it. Missing, duplicate, or extra sites reject preparation. Handler kind,
declaration order, vector position, registry slot, and element traversal order are never association
keys; two same-kind listeners may be reordered internally without crossing callbacks. A site
coordinate is compact, code-free integration metadata for one Window candidate, not an
author-facing name or stable identity that may be reused across publications. Window Subscription
callbacks use the same exact preparation association, while their pending handler separately
validates the source render attempt.

If the listener panics after entry, the Entity revision and placement invalidation follow ADR
0344's entered-update rule, while the typed handler result and semantic request output are
discarded. Fret does not claim rollback for arbitrary mutation through `&mut V`.

A stale Entity, a closing owner, or same-Entity reentrant update fails closed according to the
Entity contract. The wrapper never silently calls the listener without the View, and never falls
back to mutable application access.

`RenderOnce` components have no independent Entity and therefore do not gain a hidden listener
owner. They may receive an explicit Entity handle from their owner or use a specialized stateless
handler whose concrete context cannot create persistent component state.

Specialized pointer, drag, external-drag, and platform-text APIs may name their concrete contexts
when their operation cannot be expressed through `UpdateCx<V>`. That advanced lane does not change
the ordinary three-argument listener shape and does not require a host trait.

### 6. Replace Model-shaped state rather than renaming it

`Model`, the retired model store, and raw TypeId globals do not appear in the new contexts. Existing
`models_mut().insert(...)` call sites are not migrated to a differently named unscoped store.

State ownership follows these rules:

- identity-local state is a field of the current View or another `Entity<T>`;
- independently shared mutable state is an explicitly owned Entity;
- ambient or service state is a scoped Resource installed through an Extension;
- state creation occurs during owner/View initialization or through an explicitly owner-bound
  `UpdateCx` capability;
- a callback may capture typed Entity/Resource handles, but not an application/store lease.

This preserves explicit lifetime, observation, teardown, and CodeEpoch attribution. It also keeps a
stateless component stateless instead of rebuilding the retired local-state helper through a callback escape hatch.

### 7. Give focus and pointer handlers named operations

`FocusActionCx` exposes focus movement, request, clear, and restoration through typed focus handles
and target IDs. It does not expose the focus tree or a mutable UI tree.

`PointerActionCx` exposes:

- current target bounds and normalized pointer coordinates;
- capture and release for the current pointer;
- cursor selection through the portable cursor vocabulary;
- `prevent_focus_on_pointer_down()` for that precise default action;
- named paint/layout/hit-test/semantics invalidation helpers as applicable;
- semantic internal-drag initiation and transition operations.

It does not expose raw `DefaultAction`, raw `Invalidation`, the mutable hit-test tree, or an
arbitrary prevent-default hook. Each suppression or invalidation capability must name the invariant
it changes so later pipeline phases remain auditable.

### 8. Keep drag state code-free and payload state owner-bound

`DragActionCx` and the drag subset of `PointerActionCx` expose an immutable, code-free
`DragSnapshot` plus semantic `begin`, `move`, `activate`, `cancel`, and `finish` operations. The
snapshot may contain stable IDs, drag kind, source window/target, normalized position, modifiers,
phase, and negotiated operation. It cannot contain a downstream generic value.

No context returns `&DragSession`, `&mut DragSession`, `Box<dyn Any>`, or a typed payload borrowed
from retained drag state. Application payload state lives in an owner-bound Entity and the drag
snapshot refers to it only through an appropriate stable ID when needed.

`ExternalDragActionCx` receives normalized, code-free metadata and content tokens. It may advertise
or reject supported operations through typed negotiation methods. Raw OS drag objects, file
descriptors, browser objects, and platform service implementations never enter the context.

### 9. Make availability and text queries observably read-only

`CommandAvailabilityActionCx` and `TextInputQueryCx` have no mutation or request accumulator. They
may read typed Entity/Resource state and sealed invocation snapshots, then return the one typed
answer required by the query.

They cannot:

- update an Entity or Resource;
- notify, redraw, or invalidate;
- schedule timers or animation frames;
- read or write the clipboard;
- dispatch commands/actions or open URLs;
- request focus or pointer capture;
- start, mutate, or finish a drag;
- access raw `UiServices`, platform objects, or `Application`.

`TextInputEditCx` is separate and mutable only for the advertised edit target. It exposes typed
selection, replacement, marked-text, and composition operations, not `&mut dyn UiServices` or a
general action context. Query and edit outcomes remain explicit so a host can report unsupported,
stale, rejected, or handled without guessing from side effects.

### 10. Retain `HandlerId`, never callback code or pending typed payloads

The retained UI tree stores `HandlerId` plus sealed code-free binding metadata such as handler kind,
signature discriminator, route, and target coordinates. Executable callback code lives only in the
owner/epoch registry owned by `fret-runtime` and is counted as a code carrier under ADR 0336.

Registry presence is not UI activation. Window preparation reserves and validates handlers in an
inactive segment, while the current `WindowPublicationId` owns immutable handler membership. A
candidate handler rejects invocation before the head swap; an old-only handler becomes stale at the
swap even though its closure remains allocated until deferred retirement. Retained HandlerIds may be
reused across publications only when the new head explicitly includes them.

The registry entry and invocation protocol must support:

- handler kind and signature validation before payload interpretation;
- a frame-local owned UI invocation message;
- a typed response and semantic request accumulator;
- stale owner/generation/epoch rejection before context construction;
- current Window publication and handler-membership validation;
- busy/reentrant rejection without invoking a second mutable callback;
- destruction of the invocation payload and output before the dispatch lease closes.

The legacy direct-handler shape is not the final UI contract. The U8 Window-publication listener
path now erases a typed `P -> R` callback behind a checked `HandlerInvocation`, validates protocol
and payload/result types, and keeps that erasure in the counted runtime registry. It still lacks the
semantic request accumulator and the specialized action contexts required by this ADR. Any erasure
remains a frame-local or registry-owned code carrier and cannot enter a retained product.

U8's placement-local source callback uses the same inactive handler installation, immutable
current-publication membership, typed invocation, and runtime-derived Window scope before it opens
`UpdateCx<V>`. `ViewCx::subscribe` itself runs during rendering and only declares desired source
state; it is not a UI handler context and grants no event-time, platform, application, scope, or raw
dispatcher authority. The namespaced source adapter receives only the narrow activation capabilities
needed to install and unregister target ingress.

A typed application action value is owned by one synchronous invocation. It is delivered directly
to its validated HandlerId and destroyed before return. The current pending payload store using
`Box<dyn Any + Send + Sync>` and a tick TTL is deleted. If asynchronous or cross-process delivery is
needed, a separate API must define a versioned code-free DTO; it cannot reuse the typed UI action
lane.

No migration enum may hold either a callback or HandlerId. `CallbackOrHandlerId`, embedded callback
fallbacks, and dual dispatch doctrines are forbidden.

### 11. Do not detach a handler context

All context use is synchronous. A context cannot be captured by a future, Task, Subscription,
timer, platform completion, or deferred callback.

An ordinary View listener that needs asynchronous work starts owner-bound work through its
`UpdateCx<V>` under ADR 0336. A specialized handler first enters a checked Entity update and uses
the resulting `UpdateCx<T>`. The asynchronous work captures explicit Entity/Resource handles and
code-free inputs, not the UI context, invocation message, or output accumulator.

Semantic requests emitted by a handler are origin-tagged by the dispatcher. A context never gets an
arbitrary `invoke_handler` or queue-push primitive that could bypass route, kind, signature,
reentrancy, or owner/epoch validation.

### 12. Keep unapproved capabilities absent

The first implementation intentionally does not grant a concrete UI handler context any of these
capabilities directly:

- Entity or Resource allocation;
- Resource mutation;
- Task, Subscription, or detached future creation;
- Extension install, replace, or uninstall;
- Window/Workspace create, close, or ownership transfer;
- arbitrary cross-window mutation;
- raw filesystem, network, process, platform, renderer, or GPU access;
- mutable retained-tree, layout-engine, semantics-tree, or renderer-frame access;
- user-defined type erasure in a retained product or queue.

Some operations remain available through an owner-bound `UpdateCx`, scoped Resource service, or
target port. Adding one directly to a UI context requires an ADR amendment, an authority-matrix
update, compile-fail evidence for every narrower context, and a code-free/owner-epoch analysis. A
convenience method is not sufficient justification for widening all handlers.

### 13. Keep crate ownership singular

The ownership split is:

- `fret-core` owns code-free UI IDs, input values, drag/text snapshots, and portable result values;
- `fret-runtime` owns `Application`, Entity/Resource transactions, `HandlerId`, owner/epoch code
  registries, validation leases, carrier accounting, and origin-tagged request processing;
- `fret-ui` owns the concrete context family, context construction after validation, handler-kind
  mapping, listener lowering, and UI dispatch wiring;
- target hosts normalize native/web events and fulfill portable service requests, but do not
  implement UI action capabilities;
- `fret` may re-export the ordinary listener surface and a curated advanced context module, but
  does not own another context or dispatch implementation.

Backend embedding contracts may expose target/service ports. They cannot expose mutable
`Application` through an action-host adapter.

### 14. Land handler context and retention migration atomically

The U7 context migration and U9 retained-callback migration form one architectural change. The
workspace does not publish concrete contexts while retained nodes still own callback closures, and
it does not replace callbacks with HandlerId while teaching host traits as the authoring surface.

The completed slice must:

1. introduce the registry invocation message, signature validation, output accumulator, and
   concrete contexts;
2. lower every UI callback into a pending owner/epoch handler reservation and install it only in an
   inactive Window publication segment;
3. replace retained callback fields with HandlerId and code-free metadata;
4. migrate View call sites to `ViewCx::listener` or an explicitly specialized concrete context;
5. move Model state into View/Entity/Resource ownership;
6. delete pending typed-payload TTL storage and raw drag payload access;
7. delete all host traits, extension traits, adapters, forwarding aliases, and compatibility
   features in the same slice.

There is no supported mixed mode and no published compatibility crate.

The U8 transition now includes a runtime Window publication head, placement render attempts,
publication-scoped Resource dependency membership, pending owner-bound listener lowering, an
inactive UI handler segment, immutable handler membership, and one typed activation bridge. These
mechanisms are current implementation evidence for handler reachability, but they do not migrate
the legacy pointer/keyboard/accessibility paths or prove the complete code-free retained-product
contract.

The vNext plan deliberately orders U7 before U9, so one narrow unpublished transition is allowed
between those units. During that transition, concrete contexts and the direct
`fret_runtime::Application` boundary may coexist with retained callback fields only when all of the
following remain true:

- the transition is not published, re-exported by the taught facade, or presented as an aligned
  authoring contract;
- no `UiHost`, `Ui*ActionHost`, adapter, forwarding alias, public context constructor, or
  replacement catch-all host trait is retained to make the two generations interoperable;
- every remaining retained callback is explicit U9 replacement evidence, the old-surface ledger
  shrinks monotonically, and no new callback-bearing retained product is introduced;
- this ADR remains `Not implemented` until every retained callback path uses publication-gated
  `HandlerId` metadata, specialized contexts and semantic results are complete, Model state is
  removed, and pending typed-payload storage is deleted;
- U9 removes the transition before any supported vNext release or cold-author preflight.

This exception changes commit sequencing, not the target contract. It is not a supported mixed
mode, compatibility promise, or evidence that concrete contexts alone align this ADR.

## Relationship to Other ADRs

This ADR amends:

- ADR 0334 by defining the owner-bound `ViewCx::listener` path and the concrete specialized
  event-time contexts without widening the ordinary noun budget.
- ADR 0336 by defining the UI-specific HandlerId/signature/invocation boundary and forbidding
  callback code or typed pending payloads in retained products.
- ADR 0338 by assigning runtime validation to `fret-runtime`, context/dispatch ownership to
  `fret-ui`, and normalized event/service forwarding to target hosts.

ADR 0340's accessibility ingress uses the same boundary: semantics coordinates and the advertised
binding are validated first, then the target HandlerId is invoked with the narrow context required
by that action. Accessibility hosts do not gain a separate action context or hook fan-out path.

ADR 0344 amends activation and invalidation details: render-time listener creation is detached,
handler registration alone never makes UI code reachable, one Window publication head activates
bindings and handler membership together, and successful Entity updates invalidate published
placements without a `NotifyOwner` request.

## GPUI Comparison

Fret adopts GPUI's high-value authoring outcome: a render context can bind the current View so an
event callback reads naturally as `|view, event, cx|` and does not manually capture/reopen itself.

Fret deliberately differs at the authority and retention boundary:

- GPUI's Window/App contexts expose a broad integrated application surface; Fret's UI handler
  contexts expose a closed capability set.
- Fret distinguishes read-only availability/text-query contexts from mutable handlers in the type
  system.
- Fret retains HandlerId and code-free metadata rather than callback code in UI products.
- Fret validates owner generation, CodeEpoch, handler kind, and signature before creating a
  context, making live-code stale entry fail closed.

The goal is comparable first-hour ergonomics with a smaller authority blast radius and a provable
live-code boundary, not API novelty for its own sake.

## Consequences

### Positive

- Ordinary stateful callbacks become shorter and harder to misuse than manual weak-Entity capture.
- Handler signatures document authority at the call site.
- Read-only queries cannot accidentally mutate state or emit effects.
- Runtime invariants are enforced once rather than by every host-trait implementation.
- Retained UI products remain code-free and can survive frames without retaining user callbacks.
- Model, raw Effect, mutable Application, and raw drag payload escape hatches disappear together.
- Native, web, accessibility, tests, and ecosystem components share one dispatch doctrine.

### Costs

- Every callback field and call site must migrate in one coordinated break.
- Common inherent methods are repeated across concrete contexts.
- Registry invocation needs typed signature validation and output plumbing beyond the current
  `HandlerFn` shape.
- Tests that used fake host-trait implementations need dispatcher fixtures or focused context
  harnesses.
- Specialized APIs must resist adding broad capabilities for local convenience.

## Rejected Alternatives

- **Keep object-safe host traits but remove a few methods:** downstream implementation and optional
  invariant enforcement remain, while Model/Application escapes return through future extensions.
- **Use one universal `UiCx`:** every handler gains mutation, focus, pointer, drag, text, and effect
  authority; read-only contracts become conventions.
- **Expose `&mut Application` like GPUI:** improves local convenience but defeats capability review,
  code-free dispatch ownership, and future host isolation.
- **Make contexts dereference to a common base:** hidden authority and trait-style API growth return
  through method resolution.
- **Keep Model as a callback-only convenience:** preserves a second state doctrine and weakens
  owner/epoch teardown.
- **Retain callbacks behind `Arc`:** changes allocation ownership without removing executable code,
  vtables, or old-epoch drop glue from retained products.
- **Use callback-or-ID during migration:** creates two dispatch semantics and prevents a reliable
  code-free source gate.
- **Keep pending typed payloads with a short TTL:** time-bounded retention is still typed retention;
  expiry also makes synchronous action semantics nondeterministic.
- **Expose mutable DragSession for flexibility:** permits payload/type-erasure escape and bypasses
  transition invariants.
- **Give query handlers a mutable context and rely on discipline:** side-effect freedom becomes
  untestable at the interface boundary.
- **Require every View to capture a WeakEntity:** repeats owner information, adds stale boilerplate,
  and makes the ordinary path less ergonomic than the framework can guarantee.

## Required Evidence and Gates

Alignment remains `Not implemented` until all of these pass:

- source gates report zero `UiActionHost`, `UiFocusActionHost`, `UiDragActionHost`,
  `UiPointerActionHost`, `UiCommandAvailabilityActionHost`, `UiActionHostExt`,
  `UiActionHostAdapter`, and equivalent forwarding aliases outside historical docs;
- compile-fail fixtures prove contexts cannot be constructed downstream, dereference to
  `Application`, access Model/raw Effect, implement a host capability, escape to `'static`, move to
  another thread, or use mutable operations from availability/query contexts;
- handler registry tests cover owner generation, CodeEpoch, slot generation, target, route, kind,
  signature, Window publication membership, inactive reservation, busy/reentrant, stale, and
  panic-restoration outcomes before context construction;
- a retained-product type/source gate proves mounted elements, hook tables, focus/hit-test/layout/
  paint/semantics products, queues, and caches contain only HandlerId plus sealed code-free metadata;
- carrier census tests prove callback registry entries, invocation messages, typed action values,
  contexts, and output accumulators reach zero before safe point and old-epoch zero;
- `ViewCx::listener` fixtures compile with the literal `|view, event, cx|` form, capture no self
  Entity/WeakEntity, open exactly one checked update, forward typed results, and fail closed for
  stale or reentrant targets;
- same-kind listener and distinct placement-local Subscription callbacks remain attached to their
  exact render sites when installation/declaration order changes; duplicate, missing, or extra site
  coordinates fail preparation rather than falling back to positional pairing;
- typed action tests prove synchronous owned delivery and source gates prove the pending
  `Box<dyn Any>` TTL store and callback-or-ID carriers are absent;
- command availability and text query tests prove zero mutation, manual notification, invalidation,
  request, focus, pointer, drag, and queue side effects;
- pointer tests cover bounds, capture/release, cursor, focus suppression, and each named
  invalidation helper without raw DefaultAction/Invalidation access;
- internal/external drag tests cover code-free snapshots, legal transition order, cross-window
  identity, stale rejection, and absence of retained generic payloads;
- platform text tests cover query/edit separation, UTF-16 ranges, selection, marked text,
  composition, geometry, stale target rejection, and no raw UiServices escape;
- native, web, accessibility, and mock-dispatcher conformance tests produce the same validation and
  typed outcomes;
- first-hour counter/todo, stateful child, command palette, text editor, drag, and workspace probes
  use `ViewCx::listener` or a named concrete context with no host adapter or manual self update.

## Reference Evidence

- Public authoring and listener owner: ADR 0334
- Runtime code ownership and code-free retention: ADR 0336
- vNext crate and host ownership: ADR 0338
- Accessibility action ingress: ADR 0340
- Current callback-bearing transition surface: `crates/fret-ui/src/action/`
- Current handler registry shape: `crates/fret-runtime/src/handler.rs`
- Current platform text dispatch: `crates/fret-ui/src/tree/ui_tree_text_input.rs`
- GPUI Entity-bound listener: `repo-ref/zed/crates/gpui/src/app/context.rs`
- Pinned reference policy: `docs/repo-ref.md`
