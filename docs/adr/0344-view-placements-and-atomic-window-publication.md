# ADR 0344: View Placements and Atomic Window Publication

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "partially-aligned",
  "vnext_contract_domains": [],
  "supersedes": [],
  "amends": [
    "0335",
    "0339",
    "0341",
    "0342",
    "0343"
  ]
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Partially aligned

Date: 2026-07-15

Last amended: 2026-07-22

Decision owner: View placement identity, render-attempt isolation, Window publication coordinates,
single-head UI visibility, publication-scoped handler and dependency reachability, and retirement
failure semantics.

## Context

ADRs 0334-0343 establish the vNext Entity/View, scoped Resource, code ownership, Query, handler,
advanced Element, and virtual-list contracts. Their original wording still leaves one hard problem
underspecified: which identity owns a render and which operation makes a complete Window result
visible.

`Entity<V>` cannot be that visibility identity. One Entity may be mounted more than once, including
in different Windows. Those placements resolve different Window Resources, have different layout
and viewport state, bind different virtual-list windows, and must invalidate independently. Entity
identity owns state and normal-lifetime strong/weak ownership; it does not identify a mounted
occurrence.

At contract freeze, the implementation had several independent visibility boundaries:

- `UiTree` topology mutates directly, while `UiTree::publish_window_runtime_snapshots` separately
  refreshes input-context, key-context, shortcut-overlay, and command-availability snapshots;
- `ElementRuntime` and `ElementFrame` keep separate per-Window state in Application globals;
- UI products retain `Arc<dyn Fn(...)>` callbacks rather than publication-scoped `HandlerId`
  membership;
- `ResourceDependencyGraph` replaced Entity-keyed Resource observations independently of UI tree
  changes;
- view-cache membership, scroll bindings, semantics, dispatch snapshots, and retained state can be
  updated by their own paths.

U8 now provides the minimum runtime publication spine: placement and render-attempt identity,
detached candidate lowering, publication-scoped Resource dependencies, one runtime Window head,
inactive owner/epoch handler installation, immutable handler membership, current-head typed
invocation, stable-key/full-descriptor Window Subscription source reconciliation, post-commit
source activation, current-head managed ingress, and deferred retirement. U8 now connects that
transaction to safe typed `ViewCx::subscribe` authoring and a namespaced unsafe adapter protocol,
with narrow native focus and web document-visibility tracers in the future host owners. Source
activation now uses the same construction-bound Application execution ports as Entity-owned Tasks;
`WindowUiRuntime` no longer owns a replaceable executor handle. A source-bearing candidate without
those ports fails before the head swap, while a source-free candidate remains valid. The older
tree/runtime products listed above have not all moved into that spine. The vNext activation-listener
and source paths are
protected by the head, but legacy callback-bearing products can still diverge from the dependency
graph or update a membership index independently. This remains a correctness risk and makes
structural live-code replacement unprovable because a safe point needs one exact answer to "which
complete UI generation is live?"

GPUI demonstrates the ergonomic value of Entity-backed Views and placement-local rendering. Fret
keeps that authoring outcome, but requires a stronger publication protocol so code-free retention,
scoped Resources, deterministic panic behavior, and Subsecond-style structural rebuilds share one
truth.

This ADR is a breaking correction to any earlier wording that assigns render dependencies,
placement-local products, or Window visibility directly to an Entity, View value, node, boundary,
handler store, or frame-product-specific commit.

## Decision

### 1. Separate state identity, placement identity, and publication identity

The runtime uses three independent identity layers:

- `EntityId` identifies one independently owned state value.
- `RenderConsumerId` identifies one mounted View placement.
- `WindowPublicationId` identifies one complete candidate or published Window generation.

`RenderAttemptId` is a monotonic attempt coordinate within one `RenderConsumerId`. `NodeId`,
`GlobalElementId`, `ViewId`, and `BoundaryId` retain their mechanism-specific meanings and are not
aliases for any identity above.

`RenderConsumerId` is an internal integration name. An implementation may expose the clearer
internal type name `ViewPlacementId`, provided there remains exactly one placement identity rather
than parallel consumer and placement registries. It is not added to the ordinary public authoring
vocabulary.

One `Entity<V>` may have zero, one, or multiple simultaneous placements, including multiple
placements in the same Window. Each occurrence has its own placement identity, Window scope,
stable rank, dependency product, virtualizer bindings, and render-attempt sequence.

A retained placement holds only a weak Entity reference. It cannot extend application state after
the last explicit strong `Entity<V>` handle is dropped. A render attempt temporarily pins its owner
Entity and every source Entity it reads until the attempt is published or discarded.

Each placement also owns one internal generational lifetime owner beneath the Entity owner. The
owner is reused when the same placement survives a new Window publication and is closed when a
new candidate-owned placement aborts, the current placement is omitted and retired, the Window
closes, or the parent Entity closes. This owner is not an author-facing identity and does not replace
`ViewPlacementId`; it is the quiescence root for placement-local Tasks and Subscriptions.

### 2. Render Views immutably and make successful updates the only state-change signal

The View contract is:

```rust,ignore
pub trait View: 'static {
    fn render(&self, cx: &mut ViewCx<Self>)
        -> impl IntoElement + use<Self>;
}
```

Rendering cannot mutate Entity state. `ViewCx` observes the owner revision automatically and records
other Entity and Resource reads against the current placement attempt. Reading the owner Entity as
an ordinary dependency is an error (`SelfDependency`) rather than a silently discarded edge.

Every entered `Entity::update` advances exactly one Entity revision and automatically invalidates
every current placement whose published dependency product reads that Entity. The owner revision
also invalidates all current placements of the updated Entity. Rejection before the update closure
is entered changes neither the value nor its revision.

An update closure that panics follows Rust's ordinary `&mut T` semantics: mutations already made to
the Entity remain, the revision advances once, current placements invalidate, runtime access
invariants are restored, and then the panic resumes. The handler result and semantic request output
are discarded, and no candidate Window publication becomes visible. Fret does not claim generic
rollback for arbitrary `T` or for nested Entity updates because `&mut T` provides neither a prior
snapshot nor a reversible mutation log. Callers that require domain rollback stage a replacement
value or transaction explicitly and assign it only after fallible work succeeds.

There is no public `notify`, `cx.notify()`, or parallel dirty flag required for correctness. Explicit
redraw and animation-frame requests remain semantic scheduling operations; they do not stand in for
committed state revision.

### 3. Record dependencies per placement attempt

Entity, Resource, Query-entry, and optional-absence observations belong to one
`RenderAttemptId`, not to the Entity value. Nested `RenderOnce` lowering through `ComponentCx`
borrows the enclosing attempt and records into the same product. A child `Entity<ChildView>` opens a
different placement and attempt because it has independent mounted identity.

Each attempt captures:

- placement identity, rank, and monotonic attempt sequence;
- owner Entity identity and revision;
- Window scope and its monotonic resolution stamp;
- current `CodeEpoch` and counted frame/code leases;
- exact Entity revisions and resolved Resource slot states read during rendering.

Any Workspace attach, detach, or reattach advances the Window scope resolution stamp, even when a
particular Resource still resolves to the same slot. Preparation rejects a draft whose owner,
scope stamp, epoch, dependency revision, or placement generation is stale.

Attempt publication is monotonic. If attempt 2 commits before attempt 1, attempt 1 fails with
`SupersededAttempt`. Attempts may commit in build order when each remains fresh. A Window candidate
contains at most one attempt for a given placement.

Sealed render drafts own their validation coordinates and temporary leases. They do not borrow the
placement container at the Rust type level. Dropping or replacing a placement before preparation
makes its draft stale through generational validation.

### 4. Make Window the minimum UI visibility unit

One live Window owns one generational Window Resource scope and exactly one runtime-owned
`WindowPublicationHead`. Host/window coordinates must be created with or losslessly bound to that
runtime identity; production UI code cannot carry an unrelated `AppWindowId` and `ScopeId` pair
without a checked one-to-one binding.

The following products share one `WindowPublicationId` and become visible together:

- retained tree topology and sealed element/node records;
- placement membership and committed render-attempt coordinates;
- advertised UI bindings and the inactive handler segment;
- render dependency products and their reverse-index coordinates;
- view-cache, virtual-list, scroll, focus-repair, dispatch, semantics, hit-test, and accessibility
  membership products needed to interpret that tree;
- code-free kernel-state and resource-release deltas;
- every other Window or boundary product whose meaning depends on the candidate topology.

There is no second `current`, `rendered`, or independently committed head in `fret-ui`. A retained
artifact is authoritative only when its publication equals the Window's current runtime head.

The `fret-runtime` layer owns `WindowPublicationId` allocation and the head because handlers,
dependency invalidation, Resource scope attachment, and live-code admission must validate it without
depending on UI implementation types. `fret-ui` owns the concrete Window UI arena and sealed UI
products. It does not own another visibility switch.

### 5. Build a complete detached candidate

The UI integration follows one forward-only transaction:

```text
WindowBuildDraft
-> SealedWindowFrame
-> PreparedWindowPublication
-> one WindowPublicationHead swap
-> deferred retirement
```

`WindowBuildDraft` is detached from the current publication. View rendering, nested component
lowering, advanced Element phases, handler construction, dependency recording, reconciliation,
membership construction, and kernel-state changes write only to the candidate.

Build code cannot mutate the current tree, handler reachability, dependency graph, element-state
map, Node membership, or placement-attempt marker. Stable identity allocation may use an explicit
`WindowNodeRegistry`, but candidate liveness and topology remain unpublished until the head swap.

Interaction state that survives a rebuild is read as a code-free published snapshot and produces a
detached candidate patch or replacement snapshot. A render panic cannot leave partially mutated
focus, capture, scroll, text, selection, virtualizer, or kernel state. Generic element-local
`Box<dyn Any>` state is deleted; business state belongs to Entity/Resource and sealed mechanism
state uses closed kernel-owned value kinds.

### 6. Seal before any visibility work

Sealing ends all user rendering and normal draft mutation. It validates and normalizes topology,
keys, placement uniqueness, dependency products, binding descriptors, authoritative membership,
session-state projections, resource deltas, and release ownership into one closed candidate.

Advanced Element layout, prepaint, and paint may stage sealed products into the current draft, but
no phase publishes a retained product directly. A cache hit may replay only a product from the
current publication. If cached work requires patch-domain execution, the exact placement is
invalidated and rerendered.

Virtual-list window products, query observer bindings, and membership indexes are placement-local
facets of the sealed candidate. Mounting the same Entity twice creates independent Window Resource
resolution, viewport products, observer liveness, and invalidation targets.

### 7. Perform every fallible operation during prepare

Preparation receives the sealed candidate and exclusive access to the relevant runtime/UI stores.
It performs all operations that may fail:

- current-head, owner, epoch, scope, revision, placement, and attempt validation;
- handler origin, route, target, protocol, signature, and duplicate-binding validation;
- census registration and inactive code-registry insertion;
- dependency normalization and reverse-index construction;
- complete topology, membership, state, resource, and release validation;
- every allocation and capacity reservation required by installation and retirement;
- installation of all candidate artifacts into inactive arenas under one
  `WindowPublicationId`.

Preparation does not make the candidate reachable. Dropping an uncommitted preparation leaves the
old head authoritative and queues candidate cleanup through the panic-isolated retirement path.
`Drop` itself does not invoke patch-domain code or claim rollback after destructive cleanup.

`PreparedWindowPublication` and its draft/attempt/swap companions are sealed, type-state,
`#[doc(hidden)]` cross-crate integration machinery. They are public only because `fret-runtime`
and `fret-ui` are sibling crates; they are not re-exported by the taught facade or ordinary
preludes. `#[doc(hidden)]` is discovery control rather than Rust visibility or a compatibility
promise, so this module remains an explicit advanced integration contract until the transaction
owner can be represented by one narrower session capability.

### 8. Commit with one infallible head swap

Commit has these non-negotiable properties:

- it returns no `Result`;
- it performs no allocation;
- it invokes no callback or user code;
- it runs no destructor or resource release;
- it mutates no per-consumer `HashMap` or `HashSet` indexes;
- it performs exactly one `WindowPublicationHead` replacement.

That replacement is the linearization point. The new tree, bindings, handlers, dependencies,
placement attempts, and membership products become visible together. The old publication becomes
stale at the same point.

`PreparedWindowPublication::publish` transfers its exclusive `Application` borrow into the
post-commit `WindowPublicationSwap`. Safe Rust therefore cannot start or publish a competing Window
candidate, close the Window, mutate Entity/Resource state, or otherwise recover application
authority until source activation and deferred retirement finish, or until dropping the swap takes
the fail-closed cleanup path. This serializes the complete publication transition rather than only
the head replacement.

`PreparedRenderBatch::publish` is not a parallel public commit boundary. Dependency preparation is
an internal facet of `PreparedWindowPublication`; per-consumer graph replacement and attempt commit
must be completed in inactive products before the head swap.

A build failure, validation error, stale attempt, panic, or dropped draft preserves the entire
previous Window publication. The runtime does not attempt mutation-journal rollback of a partially
visible candidate because no candidate is made partially visible.

### 9. Gate handlers by publication reachability

`HandlerId` continues to identify an owner/epoch-attributed generational code-registry slot. It does
not encode `WindowPublicationId`; code identity and UI reachability are separate concepts.

UI handler preparation inserts closures into a counted inactive segment and builds immutable
publication membership. Retained bindings store `HandlerId` plus sealed route/kind/signature
metadata. Dispatch validates all of the following before constructing a handler context:

- the HandlerId owner, generation, and `CodeEpoch`;
- the Window scope and current `WindowPublicationId`;
- membership of that HandlerId in the current publication's handler segment;
- advertised element binding, target, kind, route, and typed protocol.

Preparation associates each pending callback with its advertised UI binding through an opaque
monotonic site coordinate allocated by a counter shared across every render attempt in the detached
Window candidate. This coordinate is compact transaction metadata, not public element identity and
not stable across publications. The pending handler separately retains and validates its exact
`RenderAttemptId`. Runtime installation canonicalizes the inactive handler segment by site. The
preparation-only association carries the site to UI sealing, which strips it before the head swap;
retained `WindowHandlerBinding` values do not store the site. The runtime and UI sealing paths reject
duplicate, missing, or extra sites. They never zip vectors or infer association from handler kind,
declaration order, registry slot, or traversal order. Subscription callbacks participate in the
same preparation association before their placement/key source bindings are installed.

A candidate handler cannot run before the head swap. An old-only handler becomes stale immediately
after the swap even though its closure remains allocated for deferred retirement. Render-time
handler construction never calls a live `register_typed_handler` path and never relies on fallible
unregistration to undo a later Window build failure.

Direct non-UI runtime handlers may use a different explicitly scoped activation contract. They
cannot bypass publication membership when referenced from a retained Window product.

### 10. Gate dependency invalidation by publication reachability

Dependency reverse-index entries carry Window and publication coordinates. Entity or Resource
mutation queries the indexed candidates, filters them against each Window's current head, and
returns exact current placement IDs. Inactive or retired products cannot schedule rendering.

Prepare constructs and reserves the complete new dependency segment. Commit does not insert or
remove individual reverse-index entries. Old index entries may remain physically present until
retirement, but publication validation makes them semantically unreachable.

Entity destruction and placement detach are distinct:

- detaching one placement removes only that placement from future publications;
- dropping the last strong Entity owner invalidates every current placement of that Entity;
- neither a placement nor an old dependency product can resurrect the Entity.

### 11. Reconcile Window subscriptions by placement and stable key

A Window-scoped Subscription is desired render state, not an external side effect performed by
`View::render`. `ViewCx` records an inactive declaration addressed by `(placement, stable key)`.
Prepare validates and reserves its code/owner/membership products without installing the external
source. After the single Window head swap, an explicit post-commit phase activates new bindings.
That phase first reserves executor admission for every new source. If any reservation fails, every
already-acquired permit is abandoned and no source activator runs.

The dispatcher/spawner pair is fixed when the `Application` is constructed. Window UI code cannot
install, replace, or retrieve it, and a `WindowUiRuntime` cannot carry an independent spawner. The
post-commit activation capability passes the exact Application dispatcher to every source adapter;
an adapter cannot retain a separately configured dispatcher for its managed driver or ingress wake
path. A source-bearing candidate validates both ports before inactive handlers or sources become
committed products; absence preserves the old Window head and starts no registration.

The declaration identity is exactly `(placement, stable key)`. Reuse compatibility separately
requires exact equality of the complete code-free source descriptor, including every parameter
that changes which external source is registered and whether its unregister driver is `Send` or
thread-affine `Local`. Its derived fingerprint is diagnostic only and is never compatibility
authority. The same identity and equal descriptor reuse exactly one external registration while the
next publication atomically replaces its callback binding. The same identity with a changed
descriptor retires the old registration and activates a replacement. A new placement creates a
distinct binding even when both placements render the same Entity. Duplicate keys in one placement
fail prepare.

Executor admission is reserved for the declared send/local lane of every new source before the
first activator runs. Mixed-lane partial failure abandons every acquired permit and activates zero
sources. The public authoring method is safe; implementing a source is an unsafe advanced adapter
contract. The adapter must provide a complete canonical descriptor, emit only payloads accepted by
its decoder, consume the dispatcher supplied by activation, and submit the complete unregister
driver before making runtime ingress reachable. The executor lane is constructed into that
descriptor; there is no independent adapter constant or dispatcher that can disagree with
reconciliation identity and Application execution ownership.
Raw receivers, permits, source IDs, placement ownership, and publication coordinates never enter
ordinary View authoring.

Prepare fixes source order once as `(placement stable rank, stable key)`. The current publication
retains an exact source-to-rank index. Each Window inbox inserts its source into one kernel-owned,
per-Window ready set only on an empty-to-ready transition; repeated payloads and concurrent producers
therefore enqueue the source once. Drain takes only those ready IDs, filters them through the current
publication index, and sorts that ready subset by the prepared rank. It never enumerates every
current source. Replacement, retirement, Window close, and Application shutdown remove the exact
source from the ready set before its inbox can remain externally reachable. A wake panic records an
accounting failure and re-enrolls the source while the inbox is still open, including when another
host turn consumed the preceding ready ID and payload before the wake returned.

A removed or changed declaration becomes unreachable at the head swap; physical cancellation,
external unregister, callback-lease drain, and owner quiescence continue in retirement without
rolling back the new head. Ingress validates current membership before payload interpretation.
Post-commit activation failure or panic also does not roll back the head: the affected binding
enters a failed, unreachable state, any possibly partial registration is fenced and closed, and the
first failure requests sticky supervised restart. Retrying an ambiguous activation is forbidden
because it could duplicate an external registration. There is no `move_subscription_to_window`,
render-cadence registration, or caller-supplied placement/scope/origin.

The ordinary publication API reports this state as
`AuthoringError::WindowSubscriptionActivationRestartRequired { publication }`. The returned
publication ID names the already-committed head; this error is not a claim that publication failed
or rolled back. If platform-Window resolution fails after commit, every prepared source is aborted
before restart is requested. A source-free publication does not require a platform binding merely
to complete its empty activation phase.

Activation commits the Subscription reverse index and its active-or-cancelling state before running
owner reaping or other arbitrary destructor work. A reaper panic can request restart and begin
cancellation, but cannot strand a source in an unindexed activating state. Physical retirement
compares only against the affected Window's retained publication; it does not scan unrelated Window
heads.

Window close first fences and quiesces all placement owners, then tears down Window Resources. A
non-cooperative unregister or callback timeout requests the declared restart outcome rather than
pretending cancellation is completion.

### 12. Keep Query and virtualization subscriptions placement-local

Query cache/fetch liveness and render invalidation are separate responsibilities. A declarative
query binding belongs to the current placement and resolves `QueryClient` through that placement's
Window scope. It becomes active with the Window publication and remains active across valid cache
reuse without using frame cadence as liveness.

A Query observer maintains cache/fetch liveness; it is not an Entity-owned render subscriber. A
View renders Query data by reading the Query-entry Entity through its placement attempt. Updating
that entry then invalidates every current placement that read it. Two placements of one View may
resolve different Window-scoped Query clients and own independent observers.

Likewise, virtual-list prepaint invalidates the exact placement that owns the viewport binding.
Entity state updates may invalidate all placements, while scrolling one occurrence cannot dirty
another occurrence merely because both render the same Entity.

### 13. Retire after commit without rollback claims

Commit appends the superseded publication to a pre-reserved retirement queue. Retirement runs only
outside the head-swap critical section and may:

- remove retired dependency and handler segments;
- unregister code-registry slots;
- release Entity/frame/code leases;
- apply code-free kernel resource-release batches;
- destroy candidate or old-epoch code carriers under census accounting.

A retirement failure or destructor panic does not roll back the new head. The runtime isolates the
panic, poisons affected admission, retains a named census blocker, and requests supervised restart.
Claiming successful rollback after the head changed would be false because external observation or
destructive cleanup may already have occurred.

Window close uses the same discipline: close the entry gate, publish or install a closed head as
defined by the Window lifecycle, drain outstanding work, retire products, and close the Window
Resource scope in deterministic order.

### 14. Coordinate multi-Window live-code rebuilds at the safe point

Window is the smallest UI artifact and visibility unit. A live-code epoch transaction may prepare
multiple Window publications, but user dispatch and presentation remain closed while it swaps their
heads and advances the code epoch under the runtime safe-point protocol. No callback can observe an
intermediate set of Window heads.

If any Window candidate fails before the irreversible epoch boundary, every old head remains
authoritative. After an irreversible code patch, inability to install the complete prepared set is
a poisoned/restart outcome, not a claim that old code can safely resume.

## Crate and Module Boundary

The target ownership is:

| Owner | Responsibility |
| --- | --- |
| `fret-runtime` | `WindowPublicationId`, Window head, placement/attempt validation, inactive handler and dependency segments, publication reachability checks, retirement/census coordination. |
| `fret-ui` | `WindowUiRuntime`, detached build, sealed tree/element/membership/state products, inactive UI publication arena, and `PreparedWindowPublication` orchestration. |
| host/runner crates | OS event translation, target lifetime, redraw/present scheduling, and invoking the integrated Window transaction; no independent UI current head. |
| ecosystem crates | Components and policy expressed through View/RenderOnce/Entity/Resource; no publication or registry authority. |

`UiTree` becomes a sealed/published product or an internal builder facet, not a host-owned mutable
truth passed independently beside Application state. `ElementRuntime`/`ElementFrame` per-Window
globals and `UiHandlerBindingStore` current/building maps are replaced rather than wrapped in a
compatibility facade.

## Relationship to Other ADRs

This ADR is a normative detailed follow-on to ADRs 0327, 0334, and 0336. Their machine-readable
primary amendments remain ADR 0336 for frame/code-free retention and ADR 0341 for authoring/handler
contexts. This ADR does not create a parallel top-level domain, but its placement and publication
rules govern their UI execution details.

This ADR formally amends:

- ADR 0335: Resource resolution is captured per placement attempt with a Window resolution stamp.
- ADR 0339: declarative Query observer liveness is placement-owned rather than Entity-owned.
- ADR 0341: rendering creates pending handlers; preparation installs an inactive segment; the
  Window head, not registry insertion, activates UI reachability.
- ADR 0342: advanced phases stage products into the Window draft and never publish nodes or release
  resources independently.
- ADR 0343: virtual-list products, membership, keep-alive, and geometry invalidation belong to a
  placement and its Window publication, not directly to an Entity/View.

As follow-on constraints, ADR 0327's named phases cannot publish independently, ADR 0334's View
contract uses immutable rendering and placement attempts, and ADR 0336's candidate carriers follow
inactive reservation, single-head reachability, and deferred retirement.

## GPUI Comparison

Fret keeps GPUI's valuable authoring properties: typed Entity/View state, direct child composition,
placement-local rendering, context-bound listeners, and frame-local advanced Elements.

Fret intentionally adds a stronger internal transaction:

- ambient reads are Window/Workspace/App Resource resolutions recorded per placement;
- handler code is owner/epoch counted and inactive until publication;
- retained products are code-free and publication-coordinated;
- a complete Window generation has one visibility head suitable for structural hot replacement.

This extra machinery is internal. It must not add ordinary author ceremony or another public state
model.

## Consequences

### Positive

- One Entity can render correctly in multiple Windows without conflating state and placement.
- Failed builds and render panics preserve one coherent previous Window, not a best-effort subset.
- Handler reachability, dependency invalidation, tree interpretation, and membership agree on one
  generation.
- Live-code safe points can identify and retire complete old UI generations.
- Stateless components remain identity-free while child Entities receive explicit placement
  identity.

### Costs

- The existing mutable mount, per-product commit, global ElementFrame, handler building map, and
  dependency replacement paths require deletion or structural replacement.
- Candidate arenas and deferred retirement temporarily retain old and new products simultaneously.
- Stable node/session state needs detached patches or snapshots instead of in-place render mutation.
- Every dispatch, invalidation, and snapshot consumer must validate publication reachability.

## Rejected Alternatives

- **Use EntityId as placement identity:** cannot represent two Window scopes or two simultaneous
  occurrences of one state value.
- **Let each subsystem swap its own current value in a fixed order:** exposes partial generations and
  requires rollback after arbitrary user-code failure.
- **Register handlers live, then unregister on failure:** unregistration is fallible and may execute
  destructors; it cannot undo an already reachable callback safely.
- **Mutate the current tree with an undo journal:** the mutation surface includes arbitrary advanced
  code, state, indexes, resources, and panics; proving a complete inverse is harder than detached
  construction.
- **Make placement hold a strong Entity:** hides ownership in the UI tree and prevents deterministic
  last-strong release.
- **Put WindowPublicationId inside HandlerId:** conflates code-slot identity with UI reachability and
  complicates non-UI handlers; publication membership is the correct activation snapshot.
- **Commit dependency products per consumer after the tree:** leaves a mixed tree/graph window and
  performs allocating index mutation inside the supposed commit step.
- **Keep two current heads and compare revisions:** comparison detects disagreement after it exists;
  it does not provide a linearization point.

## Required Evidence and Gates

Full alignment requires:

1. One Entity mounted twice in one Window and in two Windows produces independent placements,
   Resource resolution, query/virtual-list products, and exact invalidation; Entity update reaches
   all current placements while placement-local geometry reaches only its owner.
2. Dropping all explicit strong Entity handles releases the Entity even while old/current placement
   records exist; every affected current placement becomes stale without resurrection.
3. Multiple attempts for one placement commit monotonically; reverse publication fails with
   `SupersededAttempt`; batch duplicate placements and self dependencies fail closed.
4. Workspace attach/detach/reattach invalidates captured scope stamps and re-resolves Window
   Resources independently for each placement.
5. Failure injection at every build and prepare step, including render panic, handler validation,
   allocation, dependency validation, kernel-state construction, and dropped preparation, leaves the
   old Window head fingerprint unchanged.
6. Commit instrumentation proves one head swap, no `Result`, allocation, callback, destructor,
   `HashMap`/`HashSet` insertion, resource release, or per-consumer loop.
7. Candidate handlers reject dispatch before commit; old-only handlers reject immediately after
   commit; registry-slot reuse cannot make an old HandlerId reach replacement code.
8. Candidate and retired dependency entries never invalidate a placement unless their publication
   is the current Window head.
9. Tree, binding, handler, dependency, virtual-membership, scroll, dispatch, semantics,
   accessibility, and cache snapshots report one matching publication ID in diagnostics.
10. Retirement panic keeps the new head, poisons admission, names the exact census blocker, and
    requests restart without claiming rollback.
11. Kernel-state mutation during a panicking candidate leaves the old published state byte-for-byte
    authoritative.
12. Source/type gates find no independent UI current/building maps, live registration during render,
    manual observation commit, `cx.notify()` correctness path, or host-owned mutable `UiTree` truth.

The contract is now partially aligned:

- `crates/fret-runtime/src/window_publication.rs` and its private implementation modules implement
  generational placement, publication, and render-attempt coordinates; one runtime Window head;
  detached draft/prepare/publish type states; inactive handler installation; immutable handler
  membership; exact current-head invocation/invalidation; candidate abort; deferred retirement;
  render-pin ownership; per-placement child lifetime owners reused across publication and closed on
  new candidate-owned placement abort, retirement, Window teardown, or ancestor Entity teardown;
  pollable UI-managed Window retirement that waits for exact placement roots before Resource
  teardown; authority-managed publication by construction with no manual enrollment bypass;
  poisoned-owner asynchronous fencing; exact pending platform-Window continuation after restart
  admission closes; opaque Window-level retirement errors and placement-level restart diagnostics;
  candidate/retired-head reaper panic isolation; stable-key/full-descriptor source reuse and
  replacement; all-source mixed send/local executor reservation before activation; sticky-restart post-commit
  failure with an explicit committed-publication result; stable placement/key activation order;
  all-tail cleanup after partial activation; unbound-Window prepared-source abort; exact source
  reaping; shutdown fencing; one shared construction-bound process-lifetime Application
  execution-port pair with no late install or getter rather than a Window-owned spawner; and
  fail-closed Window/UI authority. UI-managed multi-Window shutdown first performs a stable,
  whole-set preflight, then moves every approved scope and owner into Closing before any structural
  finish. A resource or UI-product destructor panic requests the sticky
  `UiWindowShutdownPanicked` restart reason but does not short-circuit cleanup for another approved
  Window or overwrite the first restart reason;
- `crates/fret-runtime/src/subscription/source.rs` and `source/window_inbox.rs` own the shared
  Entity/Window descriptor, sealed activation/receiver/receipt protocol, message-count,
  per-payload, and aggregate-byte-bounded Window inbox, exact target wake, synchronous driver-drop
  fencing, decode-error retirement, and the deduplicated per-Window ready-source index. Window
  publication owns reconciliation, the source-to-prepared-rank membership index, ready-subset
  ordering, callback binding, and physical retirement rather than duplicating those source
  mechanisms;
- `crates/fret-runtime/src/resource/{application,dependency}.rs` records Resource observations as
  placement/publication consumers and filters invalidation through current-head reachability;
- `crates/fret-ui/src/{authoring,view,component,publication,window_subscription}.rs` lowers
  Entity-backed Views, stateless components, typed activation listeners, and safe typed source
  declarations into detached tree/frame/state/scroll and code-free binding products, installs them
  while inactive, joins direct and Subscription callbacks to advertisements through exact
  publication-local handler-site identity rather than vector position, strips that preparation-only
  identity from retained bindings before publication, completes source activation after the runtime
  head swap, and exposes only the Window-specific wrapper over the runtime's namespaced unsafe
  adapter protocol;
- crate-internal tests in `crates/fret-runtime/src/window_publication/tests/`,
  `crates/fret-runtime/tests/{view_publication,window_handler_publication}.rs`, and
  `crates/fret-ui/tests/{window_ui_publication,view_listener_publication,
  view_subscription_publication,view_task_publication,view_tearout}.rs` cover
  candidate preservation, exact invalidation, owner/source Entity freshness rejection,
  placement-owner Subscription quiescence after physical retirement, parent/child close merging,
  poisoned-owner cancellation and exact retry while another managed Window remains untouched,
  Window Resource teardown after unregister acknowledgement, source reuse/replacement/removal,
  duplicate-key rejection, current-membership dispatch, raw-ingress rejection, missing execution
  ports rejected before commit, post-commit
  reservation/activation failure, exact committed-publication error reporting, stable activation
  order under reversed declaration input, same-kind handler reordering without callback crossing,
  distinct-placement Subscription callback association, middle-source failure with complete
  unstarted-tail cleanup, unbound-Window cleanup, source panic normalization,
  source-registry/census reaping,
  Application-shutdown receiver fencing, Window Resource scope derivation, composed cross-Window
  Entity tear-out, stale and generic-bypass rejection, retirement, authority serialization,
  single- and multi-Window close/shutdown including whole-set preflight and panic continuation,
  opaque restart diagnostics, mixed-lane reservation, zero-record idle drain, one-record sparse
  drain, concurrent empty-to-ready deduplication, prepared ready-subset delivery order, queued
  source removal during head replacement, error-tail restoration, cross-Window isolation, and
  late-wake-panic accounting recovery,
  typed source activation/reuse with callback-generation replacement, and panic isolation;
- `crates/fret-host-winit/src/window_sources/focus.rs` and
  `crates/fret-host-web/src/document_visibility/` provide narrow target-backed source tracers
  without claiming the complete native or web hosts required by U13 and U19. Native registration is
  executed in tests. The web adapter retains its descriptor hub allocation through physical DOM
  cleanup and keeps a fenced callback alive if the browser refuses listener removal. The browser
  journey is wasm-linked but still requires a supported WebDriver to execute;
- `ecosystem/fret-executor/src/lib.rs` provides the production wasm Local-driver reservation path;
  host-side admission tests plus wasm-target check and clippy cover the compiled contract without
  claiming browser execution.

The new View activation-listener bridge has an inactive handler segment and immutable membership;
its retained UI map stores only sealed `WindowHandlerBinding` values, while executable code remains
in the runtime registry. Important products still remain outside the publication transaction.
Legacy callback-bearing hooks, semantics, accessibility, focus, input dispatch, cache,
virtual-list, Query-observer, and complete interaction-state products are not yet sealed under the
same head. Multi-Window epoch rebuild is not one transaction. The safe typed Window Subscription
path and two narrow target tracers are implemented, but complete production source families and
host event ingress remain U9/U13/U19 work; full code-free retention/source deletion remains U9
work. `UiTree::publish_window_runtime_snapshots` therefore remains a legacy local snapshot commit,
not a second Window head.

## Reference Evidence

- Current Entity-keyed Resource dependency mechanism requiring placement/publication replacement:
  `crates/fret-runtime/src/resource/{application,dependency,observe}.rs`
- Current local runtime snapshot publication boundary:
  `crates/fret-ui/src/tree/commands.rs` (`UiTree::publish_window_runtime_snapshots`)
- Current callback-bearing UI hooks requiring replacement: `crates/fret-ui/src/action/`
- Current mutable mount path requiring replacement: `crates/fret-ui/src/declarative/mount.rs`
- Current separate element frame/runtime maps: `crates/fret-ui/src/declarative/frame.rs` and
  `crates/fret-ui/src/elements/runtime.rs`
- Current retained tree root: `crates/fret-ui/src/tree/mod.rs`
- Current runtime Window Subscription contract, declaration carrier, and source registry:
  `crates/fret-runtime/src/window_publication/subscription_binding/`
- Current managed executor reservation port and Tokio/wasm implementations:
  `crates/fret-runtime/src/execution.rs` and `ecosystem/fret-executor/src/lib.rs`
- Current safe source authoring and target tracer adapters:
  `crates/fret-ui/src/{view,window_subscription}.rs` and
  `crates/fret-host-{winit,web}/src/`
- GPUI Entity/View and element references: `repo-ref/zed/crates/gpui/src/{app,element,view}.rs`
- Pinned upstream reference policy: `docs/repo-ref.md`
