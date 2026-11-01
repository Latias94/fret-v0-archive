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
  ],
  "amended_by": [
    "0345"
  ]
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Partially aligned

Date: 2026-07-15

Last amended: 2026-11-01

Decision owner: View placement identity, render-attempt isolation, Window publication coordinates,
single-head UI visibility, publication-scoped handler and dependency reachability, ordinary
code-free interaction snapshot/patch semantics, and retirement failure semantics. ADR 0337 owns
conditional cross-epoch/all-Window structural reconstruction and recovery enablement.

Implementation status is maintained only in
[`IMPLEMENTATION_ALIGNMENT.md`](IMPLEMENTATION_ALIGNMENT.md). Execution state belongs to the
[active plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) and
[workstream](../workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json).

## Context

Entity identity cannot also identify a mounted occurrence: one Entity may appear several times and
in several Windows, each with different scoped Resources, geometry, virtual windows, subscriptions,
and invalidation. Nor can tree, handler, dependency, cache, focus, semantics, and retained-state
subsystems publish independently without exposing mixed generations.

Fret needs one answer to both questions: which placement owns this render, and which complete Window
generation is live? The answer must preserve an old coherent Window on failure, make callback and
dependency reachability agree, and let safe-point teardown identify a complete old UI generation.

This ADR makes placement and publication first-class internal identities and replaces every
per-product visibility boundary with one runtime-owned Window head.

## Decision

### Logical completeness and physical sharing

ADR [0345](0345-incremental-window-products-and-scene-execution.md) permits a complete Window publication to reference immutable code-free blocks shared with its predecessor.
A single head remains the visibility boundary; unchanged physical nodes need not be cloned, remounted, or individually restamped.
The selective shell implementation described below is baseline evidence, not the required final representation.
Candidate preparation cannot mutate shared old interaction state, and old queued events remain stale even when a physical block is reused.
Ordinary V1 Extension replacement intersecting retained UI still requests restart before Closing; deferring the all-Window reconstruction coordinator does not remove that rule.


### Three independent identities

- `EntityId`: one independently owned mutable state value.
- `RenderConsumerId` (or the clearer internal name `ViewPlacementId`): one mounted View occurrence.
- `WindowPublicationId`: one complete candidate or current Window generation.

`RenderAttemptId` is monotonic within a placement. Node, element, View-boundary, handler, Resource,
and other IDs retain their distinct mechanism meanings. Placement/publication IDs are internal and
do not enlarge the ordinary authoring vocabulary.

One Entity may have zero or many placements, including several in one Window. Each placement has
its own Window scope, stable rank, observations, subscriptions, virtual products, and attempt
sequence. A placement retains only a weak Entity; UI presence cannot keep application state alive.
Each attempt temporarily pins its owner and every Entity read until commit/discard.

Each placement also owns an internal generational child owner under its Entity. It survives
republication of the same occurrence and closes on candidate abort, omission/retirement, Window
close, or Entity close. It is the quiescence root for placement-local work, not a second placement
registry or author-facing identity.

### Immutable View render and revision-driven invalidation

```rust,ignore
pub trait View: 'static {
    fn render(&self, cx: &mut ViewCx<Self>)
        -> impl IntoElement + use<Self>;
}
```

Rendering cannot mutate the owner Entity. The owner revision and every other Entity/Resource read
are recorded automatically. Reading the owner as an ordinary dependency is `SelfDependency`, not a
discarded edge.

Every entered Entity update advances exactly one revision and invalidates every current placement
that published a dependency on that Entity; owner placements invalidate automatically. Rejection
before entering changes neither value nor revision. A panic after entry preserves mutations already
made through `&mut T`, advances once, invalidates, restores runtime invariants, discards handler
result/requests, then resumes panic. Generic rollback is not claimed.

There is no public manual `notify` correctness path. Redraw and animation requests remain scheduling
operations, not state-change evidence.

### Dependencies belong to one placement attempt

Entity, Resource, Query-entry, and optional-absence observations attach to one `RenderAttemptId`.
Nested `RenderOnce` lowering records into that attempt. A child Entity opens a different placement
and attempt.

Each attempt captures placement/generation/rank, owner Entity/revision, Window scope and monotonic
resolution stamp, current epoch and frame leases, and exact Entity/Resource revisions. Prepare
rejects any stale owner, scope stamp, epoch, observation, placement generation, or attempt.

If required Resource lookup is missing:

1. the attempt fails and publishes no observation, handler, product, membership, or topology;
2. the current Window head remains unchanged;
3. before rejection, the runtime may replace the placement's **code-free unsatisfied lookup
   interest** from ADR 0335;
4. the interest is keyed by placement lifetime/generation, Resource declaration, lookup-start
   scope, and resolution stamp, and is not a partial publication;
5. only the newest outcome for `(placement, Resource declaration)` remains; success, newer failure,
   detach, owner close, rebind, or retirement clears/replaces it;
6. a committed eligible provider/graph change schedules each still-current placement at most once;
   unrelated scopes, rollback, stale generations, retired Windows, and repeated failure at the same
   stamp schedule nothing;
7. retry creates a new monotonic attempt and never promotes the failed attempt or mutates the old
   head.

Attempt commit is monotonic. If attempt 2 commits first, attempt 1 is superseded. One candidate
contains at most one attempt per placement. Sealed drafts own coordinates and leases rather than
borrowing placement storage; deletion or replacement makes them stale by generation.

### Window is the minimum visibility unit

One live Window has one generational Window Resource scope and exactly one runtime-owned
`WindowPublicationHead`. Platform Window identity and scope identity are created together or bound
through a checked one-to-one mapping.

One `WindowPublicationId` covers every topology-dependent product:

- tree topology and sealed nodes;
- placement membership and committed attempt coordinates;
- advertised bindings and inactive handler membership;
- dependency products and reverse indexes;
- view cache, virtual list, Query observer, scroll, focus/capture repair, dispatch, semantics,
  hit-test, accessibility, and text/session products;
- sealed kernel state and resource ownership/release deltas;
- all boundary products whose interpretation depends on that topology.

No subsystem has a second current/building/rendered head. A stored artifact is authoritative only
when its publication equals the runtime Window head. `fret-runtime` owns ID allocation and the head;
`fret-ui` owns concrete UI arenas and sealed products.

### Detached build, seal, prepare, publish, retire

```mermaid
flowchart LR
    A[WindowBuildDraft] --> B[SealedWindowFrame]
    B --> C[PreparedWindowPublication]
    C --> D[One infallible Window head swap]
    D --> E[Current publication]
    D --> F[Deferred retirement]
```

`WindowBuildDraft` is detached. Rendering, lowering, advanced phases, handler construction,
observation, reconciliation, membership, kernel-state patches, and resource deltas modify only the
candidate. They do not mutate current tree, handler reachability, dependencies, caches, or attempt
markers.

Interaction state needed for rebuild is read as a code-free current snapshot and produces a
detached patch/replacement. Business state remains Entity/Resource; sealed kernel state uses closed
types, never generic element-local `Any`.

Four outcomes remain distinct. An ordinary Window republication restores only an eligible
code-free interaction patch. An in-process structural epoch rebuild also restores explicitly
migratable Resource data into newly constructed values. A native supervised restart and a web full
reload restore only durable/checkpointed Resource data plus explicit attachment reconstruction, then
show the recovery outcome. Uncontrolled component-local state resets across an epoch. A controlled
draft must be Resource-backed and migratable; it cannot be smuggled through an interaction snapshot.

`InteractionSnapshot` is immutable and addressed by the current Window/publication coordinate.
The candidate derives one single-use `InteractionPatch` that targets the candidate Window,
placement generation, and stable target key/role. Prepare validates every referenced target and
fallback against the sealed candidate; commit applies the validated patch as a facet of the same
head swap. A prepared patch is bound to that exact detached candidate by an exclusive borrow or an
equivalent sealed typestate; safe code cannot apply it to another tree, and consuming apply is
infallible and single-use. Focus, selection, scroll, and declared Window/Workspace attachment may
restore when the stable target reappears. Hover, press, animation, pointer capture, and transient
overlays reset unless a separate explicit Resource contract owns their durable state. Neither
snapshot nor patch may contain a callback, trait object, `TypeId`, typed View value, raw
element-state payload, or cross-epoch drop glue.

In-process structural reconstruction freezes every managed Window's Resource-resolution edge in a
separate code-free `WindowAttachmentCoordinate`. The coordinate retains the exact generational
Window `ScopeId`, stable Window key, optional exact generational Workspace `ScopeId`, optional
stable Workspace key, and the Window resolution stamp; an unattached Window is an explicit valid
state. It is intentionally not serializable. The all-Window participant captures the coordinate
before destructive retirement and revalidates the complete set before the first retirement
mutation, after destructive cleanup before the retirement proof seals, again when reconstruction
binds, before and after each candidate build, before candidate admission, before the atomic head
publication, immediately before source activation, and on both sides of the final kernel-ready
owner-reap checkpoint. Any mismatch, including Workspace A -> B -> A ABA with the same stable keys,
fails closed without reattachment, rollback, or fallback reconstruction. Native restart and web
reload still use the separate stable-key attachment-reconstruction contract owned by the public
lifecycle/recovery units; this in-process coordinate is not evidence for that path.

Transfer eligibility uses exact code-free provenance, not `GlobalElementId` or a `Hash` transcript
alone. Fixed structural callsites, exact framework/name segments, and runtime-issued View placement
IDs may participate directly. A View placement segment appends to the exact outer occurrence path;
it never replaces that path, even when a `GlobalElementId` collision reuses the same Entity and
placement. Dynamic author keys participate only after ADR 0334's sealed
canonical `ElementKey` equality exists; the interim arbitrary-`Hash` path must fail closed, and an
unkeyed runtime-sized collection permanently poisons every descendant identity in that branch.
Probe rendering must roll back its interaction-target catalog together with its callsite counters.

Structural reconstruction never reuses a retired `ViewPlacementId` as continuity evidence. The
source snapshot instead retains a code-free occurrence map from exact `GlobalElementId` to
`(EntityId, ViewPlacementId)`, and the sealed candidate supplies the corresponding replacement map.
A source placement may rebase to a newly allocated candidate placement only when exactly one source
occurrence and exactly one candidate occurrence have the same `GlobalElementId` and `EntityId`, and
the replacement placement is unique in the candidate. The patch rewrites both the target's owning
placement and every View-placement segment in its provenance path before candidate validation.
Missing occurrences, changed Entity identity, duplicate source or candidate placement ownership, or
any other ambiguity rejects only that interaction target and resets it according to the ordinary
fallback contract; it does not reuse the retired placement or invalidate an otherwise sealed
candidate.

Focus restores in this order: the same eligible target, a valid trigger of a closing overlay, the
nearest surviving active focus-scope default, the Window default, then clear focus. It never crosses
an active modal or inert boundary. Kernel text caret/range selection belongs to the snapshot;
controlled item selection belongs to its Entity; editor/document selection belongs to a migratable
Resource; selected/checked semantics are derived. Scroll restores only to the same compatible keyed
target and otherwise clamps or resets. A framework-owned active-descendant/focus-proxy may restore
by stable semantics identity. The platform screen-reader virtual cursor is not restored and requires
re-announcement. A structural rebuild does not cross active IME preedit: it waits for an explicit
host commit/cancel outcome or takes the bounded restart-only path.

A publication-owned modal outside-dismiss request preserves its current source focus until
replacement publication captures the closing overlay and its trigger. Clearing focus at pointer
dispatch would erase that restoration evidence and incorrectly select the parent default. A
rejected typed dismissal likewise preserves the current product's focus. This does not change
the independently controlled outside-focus default of legacy layer-interaction hooks.

The publication-owned ordinary-Scroll transfer contract is deliberately publication-local. Lowering classifies
each binding as one publication-owned ordinary `Scroll` owner, an external ordinary `Scroll` owner,
a `VirtualList` owner, or an accessory. Exactly one publication-owned owner plus any number of
accessories is eligible. A `Scroll` without an author-supplied handle creates its private
`WindowElementState` slot during detached mounting. The snapshot retains only the exact stable
target, exact `ScrollAxis`, and one finite non-negative offset; it never retains a `ScrollHandle`,
`Rc`, raw pointer key, `NodeId`, viewport, or content geometry. A pointer-derived binding key may be
used only as a temporary alias check while one product is live and never as continuity identity.

The prepared patch exclusively borrows the complete `DetachedWindowUiPublication`, not only its
tree, and addresses the receiver through that product's private state slot. Exact provenance, kind,
axis, attachment, owner role, and any View-placement rebase must all agree. A missing, unstable,
ambiguous, or incompatible source leaves the candidate's publication-local baseline unchanged; it
does not force-write zero. A matching finite desired offset is installed only into the detached
candidate. Candidate viewport/content installation then clamps it to the available range and an
empty range becomes zero. The presentation contract must establish that clamp before acknowledging
the candidate's first presentation; a coordinator without that ordering proof takes the declared
recovery path.

Author-supplied/shared `ScrollHandle` state is outside this contract and the patch never writes or
resets it. Supporting that path requires separating the author control token from mounted
publication state plus an all-candidate and preserved-Window alias audit. `VirtualList` raw pixel
offset is also excluded: ADR 0343 requires stable anchor key/index, local offset/correction, and
data/spec revision. That anchor product belongs to U9c rather than the publication-owned Scroll contract.

The baseline structural-reconstruction IME coordinate is deliberately closed and payload-free.
`InteractionSnapshot` carries only `Idle | Active`; it never retains preedit text, ranges, or
platform callbacks. A coordinator without host-mediated transfer support rejects an `Active`
disposition on an exact affected retirement target after structural validation and before consuming
a retirement target, removing a runtime head or UI product, or closing an owner. An active preserved
Window does not block an unrelated retirement. A coordinator that supports host commit/cancel waits
for one explicit outcome and then prepares a fresh participant against the resolved state; it never
reuses the stale snapshot. Ordinary Window event dispatch remains admission-closed between the
accepted snapshot, repeated preflight, and retirement, so safe code cannot change the frozen IME
disposition through an uncoordinated event.

An implementation that supports only the baseline focus contract may restore an enabled
programmatic-focus target, but it must exclude text input, text area, text-input-region, and
selectable-text targets until caret, selection, and IME disposition are implemented together.
Traversal-only flags
do not block programmatic focus: a roving pressable remains eligible when it is enabled, while
`InteractivityGate` presence/interactivity and active-layer/modal reachability remain hard
boundaries.

The complete ordered focus fallback is a policy-produced, kernel-validated contract rather than a
tree-search heuristic. In line with ADRs 0067 and 0068, headless/primitive owners must emit a closed
source snapshot containing the exact focused target, stable overlay-to-trigger contexts, and the
active focus-scope chain; the sealed candidate must emit the matching eligible targets, scope
defaults, Window default, and modal/inert reachability catalog. Patch preparation resolves those
DTOs once into a candidate-bound `PreparedFocusDisposition`. The kernel must not infer an overlay
trigger from an outside-press branch, select the first DFS focusable node, or invent a default from
layout order. Without those producer DTOs, only exact eligible target or clear-focus is permitted;
the trigger, scope-default, and Window-default fallback branches remain unavailable rather than
being guessed.

Sealing ends user rendering and ordinary draft mutation. It validates and normalizes topology,
keys, unique placements, observations, bindings, membership, session-state projections, resource
deltas, and retirement ownership into one closed candidate. Advanced phases and cache replay can
only stage sealed products; any cached need for user code invalidates the placement.

### Ordinary controlled-text continuation preserves exact kernel custody

Same-epoch ordinary republication is distinct from the structural-reconstruction IME barrier
above. A controlled single-line field may continue active preedit through an unrelated ordinary
publication only when the complete editor, focus and route disposition is proven together.
An idle-only patch is a partial implementation, not complete connected text/IME support.

Preparation authenticates the source and target Window, epoch, scope, stable element/provenance,
unique Entity placement, receiving kind and current publication heads. It reads the live accepted
editor bytes, not only source props, and compares them to the candidate controlled value. An
equal-value echo preserves directed selection, horizontal offset, preedit/replacement ranges and
same-tick deduplication. An explicit different value may initialize/reset an idle editor under a
defined selection policy. A different value during active composition requires the declared host
commit/cancel outcome and a fresh preparation; it cannot silently discard preedit. Removing or
changing the focused receiving target also requires a complete compatible focus/IME disposition.

The initial receiver uses fresh, unfocused kernel ownership for a different idle value only when
the source has no pending timer/clipboard work or selection drag: its selection collapses at the
new value's end and no composition is inherited. Otherwise preparation refuses before the head
swap until an explicit host commit/cancel/cancellation disposition is implemented. Structural
Idle/Active capture reads the actual focused controlled kernel, including composition entered by
platform replace/mark, rather than treating a stale tree activity cache as the editor's state.

The private prepared plan covers changed edited controls as well as preserved shared siblings.
It stages candidate data and handler advertisements without mutating source editor/resource
custody. Before consumption it revalidates exact source state and uniqueness. After the single
head swap, it moves the eligible editor kernel, installs the new record and exact sealed handler
binding, and establishes fresh geometry before the first presentation or platform query.
Old-publication bindings and handlers reachable only from the old head cannot execute through
the new head. An eligible preserved HandlerId may retain code custody with exact fresh
publication-local membership under the carry-forward contract below. No stale geometry/blob
identity is copied as proof of current inputs; changed font/style/environment inputs retain their
ordinary cache and resource invalidation obligations.

Timer and clipboard tokens are not ordinary interaction-snapshot payloads. Their exact existing
owner routes must be prepared and readdressed to the new target before dispatch, with no duplicate
delivery, old-target cancellation or early release. A plan without that ownership proof rejects
before head swap rather than copying tokens or pretending kernel movement alone preserves them.
Abort leaves the old editor, focus, composition and resources intact. Exclusive authority remains
held from final validation through installation. Any failure after head swap, including before
the first kernel move, fences execution and requests recovery under the existing publication
fault contract.

This continuation does not add preedit bytes to structural `InteractionSnapshot`, cross an epoch,
infer continuity from a matching NodeId, or introduce a second public binding language. Copying
the editing record is permitted for a frame-local edit proposal, not as a substitute for unchanged
physical-kernel custody. All staging, metadata/reference work, allocation and retirement remain
inside ADR 0345's total-cost and memory obligations. Selection, IME commit/cancel, unrelated
publication, stale/foreign/abort, pending completion, new binding and close tests must pass before
the text target is removed from the baseline focus-only exclusion.

### Prepare performs every fallible operation

With exclusive relevant runtime/UI authority, prepare performs:

- head, owner, epoch, scope, revision, placement, and attempt validation;
- handler origin/route/target/protocol/signature/site validation;
- carrier registration and inactive code-registry insertion;
- dependency normalization and reverse-index construction;
- topology, membership, state, Resource, source, capacity, and release validation;
- every allocation/reservation needed for install, activation admission, and retirement;
- inactive installation of all candidate products under one publication ID.

Prepare creates no reachability. Dropping an uncommitted preparation keeps the old head and sends
candidate cleanup through panic-isolated retirement.

Candidate-created placements omitted from the prepared product remain addressable until placement
ranks, subscription indexes, handler membership, dependency copies, and every cleanup-result
allocation have succeeded. Only then may prepare remove those placements and hand their exact
owners to retirement. Any earlier error leaves the complete candidate available to ordinary abort.

Prepared/draft/attempt/swap types and carrier-completion hooks are sealed `#[doc(hidden)]`
sibling-crate integration machinery. They are not taught facade/prelude APIs. Their Rust
visibility exists only to cross the `fret-runtime`/`fret-ui` crate boundary and is not a
compatibility promise; carrier completion is never an `Application` facade method.

### Placement carry-forward rebinds membership, not code custody

When a placement-aware plan preserves an untouched sibling, prepare copies only its validated
code-free publication product and reacquires its exact pins and dependency proofs. The physical
HandlerId, source identity, and render-attempt identity remain under their existing runtime
custody; the candidate receives fresh publication-local Handler bindings and subscription
membership. No carried source is activated a second time, and no old-only retirement path may
unregister a source or handler that the new head still reaches. A candidate abort therefore leaves
the old publication and its physical custody unchanged; after the single head swap, old bindings
are stale and the rebound current membership is the only dispatch path. Complete Window-root
closures and one bounded nested preserved-sibling shape now consume this mechanism through the real
UI transaction. Unsupported shell shapes still select Window-root authoring before placement code
runs; resource-bearing detached reuse remains open.

The typed authoring value for each ordinary placement is separate counted custody, not a field of the
code-free publication product. A candidate route is bound to the exact Window, publication,
placement, Entity, and Entity lifetime domain. Healthy publication and retirement preflight require
complete one-to-one coverage between placement products and routes; an inactive candidate owns an
exclusive route set until abort or commit. Initial batch publication reserves the destination route
map before the head commit and installs the complete candidate set synchronously after the swap
before returning control. Reconstruction retains the same exclusive candidate custody, and close,
shutdown, or reconstruction retirement releases exact routes before placement or Extension owner
closure. Recovery teardown may observe a route already released by an earlier fail-closed step, but
every remaining route must still validate against its exact product. The route enters author code
only through a fresh admitted render attempt and does not keep its Entity alive.

The code-free product additionally retains one exact placement-authoring seed containing the
authored element coordinate, Entity/placement binding, and outer interaction placement/lineage. The
current publication alone mints a sealed snapshot of the complete seed/catalog/key/VirtualList
membership. A private detached patch holds the current route and target draft, validates the current
source head plus exact target draft/attempt/Window coordinates before author code, freezes the exact
source descendant closure, and reports deterministic rebuilt, new, and retired placement sets while
owning fresh candidate state and nested routes. The patch has no prepare, publish, or head-swap
operation; rejection, author failure, panic, and Drop preserve the current route and publication. A
Window-root patch whose source closure covers the complete current placement set can now be mounted
as one complete detached Window candidate. The owner derives cleanup authority from the exact target
publication frame, carries the patch's replacement bounds into the product, and rejects nested or
foreign-frame composition before mounting. For a complete Window-root closure, the lifecycle now
consumes the exact runtime placement plan, prepares and seals the candidate, registers external UI
retention, commits one head, reanchors the reused root route to the exact current target, installs
fresh nested routes, retires the source with an identity-bound proof, applies the VirtualRow handoff,
and activates sources only after retirement. Precommit rejection preserves the old head and route;
postcommit route-transfer, retirement, or activation failure reports a committed recovery outcome
without claiming rollback.

One nested selective shape is now supported without rerunning the Window-root authoring route. The
current base-layer tree and frame must describe the same code-free topology with exactly one
physical hole for the complete source placement closure. No source element may remain outside that
hole, no preserved identity may repeat, and the retained shell kind, canonical-key identity,
interaction binding, Handler membership, Subscription membership, and VirtualList product must all
admit exact transfer into the detached candidate. The placement patch fills the hole and the same
runtime plan, prepare, single head swap, route reanchor, source retirement, row handoff, and source
activation sequence publishes it. A fresh nested patch may introduce its first overlays into an
overlay-free current product: the same already-authored backdrop/content records enter the
existing detached mount, exact membership/handler sealing, focus initialization and head commit.
Their presence must not discard the patch and render its View again through a root retry.
Reversible rejection preserves the old head and invalidation for exact retry. Overlay-bearing
**current** products, multiple holes, unsupported retained kinds, or any tree/frame
or membership disagreement fall back before placement author code. These bounded fallbacks are the
supported atomic path for shapes that cannot prove selective composition. Resource-bearing rows
remain active-only until an exact service-release receipt exists; detached reuse is an optional
later optimization rather than permission to weaken atomicity.

A coherent current product with an explicitly incomplete retained inventory is ineligible for
selective shell reuse. It may take the same complete-root publication path before placement author
code runs; this does not upgrade the inventory or relax its Extension-departure restrictions.
Invalid publication identity and base-root mismatch remain errors rather than reuse ineligibility.

During that complete-root transaction, the source UI product is held by a private move-only transfer
guard while the remaining candidate and runtime preparation work runs. Dropping the guard before
the head swap restores the exact source publication slot; only after the swap may the guard be
consumed for source retirement. This closes the source-product custody boundary for the complete
root and supported nested paths. The nested path additionally owns the sealed preserved-sibling
shell until it either aborts before visibility or becomes the one committed target product.

### Commit is exactly one infallible head swap

Commit:

- returns no `Result`;
- allocates nothing;
- invokes no callback, source activator, destructor, or resource release;
- performs no per-consumer map/set insertion or removal;
- replaces exactly one `WindowPublicationHead`.

That replacement is the linearization point. New tree, handlers, dependencies, attempts,
membership, and all other products become reachable together; old products become stale together.

Publishing transfers exclusive `Application` authority into a post-commit swap object until source
activation and retirement finish or its fail-closed drop path runs. Safe code cannot interleave a
competing publication, Window close, or Entity/Resource mutation with that transition. Dependency
batch publication is an internal facet, not another commit boundary.

Replacement has a second linear protocol after the head swap. New source activation requires a
single-use retirement proof that binds the runtime, Window, retired publication, and swap nonce and
is produced only after every external product of the retired publication has finished destruction
and accounting. Safe sibling integrations cannot call completion directly after retaining an old UI
product. A retirement failure keeps the new head, closes ordinary admission, and skips all unstarted
activators.

The post-commit API encodes that order as separate typestates. A first publication yields an
activation capability directly. A replacement yields only a retirement-required swap and one opaque
request; consuming the exact external receipt with that request produces the proof. Proof acceptance
retires old runtime handlers, placements, and non-reused sources before producing the activation
capability. Neither the post-commit sum nor the retirement-required swap exposes source completion.

Any pre-commit error or panic leaves the entire previous head authoritative; no mutation-journal
rollback is needed because partial visibility never occurs.

Detached preparation owns the sibling UI build and runtime preparation under one exact cleanup
guard. Every fallible stage, including Handler sealing, source installation, product-attribution
registration, and mutation-after registration failure, destroys UI fields before rolling back
runtime products, carriers, or index entries. After runtime preparation and again after external
retention registration, an explicit owner-reap checkpoint must succeed before the UI product map or
head can make the candidate reachable. The checkpoint is ordinary-runtime-only except for the exact
target-derived `ExtensionClosing` authority used by reconstruction. Failure preserves the old head
for ordinary publication, leaves reconstruction heads absent, records the precise first fault, and
destroys both inactive siblings.

### Current-head execution is borrowed and fail-closed

Layout, paint, event dispatch, accessibility ingress, semantics, command-snapshot publication, and
platform text-input query/edit receive one stack-borrowed phase capability for the exact product
addressed by the runtime Window head. Nested execution reborrows that capability. It is never boxed,
retained, or implemented by installing or swapping the product through `Application` global state.
A phase cannot access a different Window or publication, and legacy global storage is not an
authority for a current-head operation. Bound text model rejection and stale-model cleanup also
clear timer targets through that exact phase rather than re-entering global state. Stateless
Window-root handlers may mutate timer and transient-event state only through a stack-borrowed port
derived from the admitting phase; the handler bridge does not expose an `Application`-only fallback.

Painting borrows the current product and appends its output to a caller-owned `Scene`. The target
host owns renderer submission, surface acquisition, and presentation, and may present only the
scene produced for the admitted frame. Those target implementations remain U12/U13/U19 work; this
ADR does not treat a host's present scheduling as a second UI publication head.

Current-head execution is not a detached candidate and does not promise generic rollback. If user
or mechanism code panics after entry, the outer Window boundary records the first exact
Window/publication/execution-phase fault, closes ordinary runtime admission, preserves the partial
product only for supervised teardown, and resumes the original panic payload. Independent cleanup
panics are isolated and cannot replace that primary fault. Only authority-driven shutdown remains
admitted; the process must not resume dispatch or presentation from the partially mutated product.
Preparing publication-owned state is part of that boundary: stale-value destructors are isolated so
all structural cleanup runs, while the first destructor panic remains the execution fault resumed to
the caller after restart admission closes.

### Handler reachability is publication membership

`HandlerId` identifies owner/epoch registry code, not UI reachability. Prepare installs callbacks in
an inactive counted segment and builds immutable publication membership. Dispatch validates owner,
slot generation, epoch, Window scope/current publication, membership, target, route, kind, and typed
protocol before context construction.

Pending callbacks and advertised bindings join through an opaque candidate-local monotonic site
coordinate. Runtime canonicalizes by site; sealing rejects missing, duplicate, or extra sites and
strips the coordinate before publication. Kind, order, vector position, slot, and traversal are
never association keys. Pending handlers separately validate their exact attempt.

Candidate handlers cannot execute before the swap. Old-only handlers fail immediately after it,
even while deferred retirement still owns their closures. Retained Window products cannot bypass
membership through a direct runtime registration path.

### Dependency invalidation is publication-reachable

Reverse indexes identify Window and publication. Mutation queries candidates, filters by each
current head, and returns exact placement IDs. Inactive and retired products never schedule work.
Prepare constructs the complete next segment; commit mutates no per-consumer index. Old physical
entries may await retirement but are semantically unreachable.

Unsatisfied required-Resource interests are the deliberate exception to publication coordinates
because their candidates never publish. They use current placement generation and scope stamp, and
only schedule a new attempt under the recovery contract above.

Placement detach removes one occurrence. Last-strong Entity release invalidates all occurrences.
Neither old dependency entries nor UI placement ownership can resurrect the Entity.

### Window Subscriptions are placement declarations

`ViewCx` records desired source state keyed by `(placement, stable key)`; rendering performs no
external registration. Prepare validates handlers, owner/membership, complete code-free descriptors,
execution ports, and reserves admission. The head swap grants reachability; post-commit activation
then installs only genuinely new sources.

All source admission permits, across send/local lanes, are reserved before any activator runs. Any
reservation failure abandons every acquired permit and starts zero sources. Source-bearing
candidates require the dispatcher/spawner fixed at `Application` construction; Window UI cannot
install, replace, retrieve, or shadow those ports. Source-free publication requires no such binding.

Identity is exactly `(placement, stable key)`. Reuse additionally requires exact equality of the
complete descriptor, including stable source kind/schema, canonical registration configuration,
and executor lane. Fingerprints are diagnostics only. Equal identity/descriptor reuses one external
registration while atomically replacing callback membership; changed descriptor retires and
replaces it; distinct placement never shares the binding accidentally. Duplicate keys fail prepare.

The activator supplied by a reusable declaration is still a counted user-code value. Preparation
must not drop it before commit. Commit transfers every such unused activator into a bucket owned by
the new publication. Before any genuinely new source activates, the runtime releases the complete
bucket with no owner reaping, runs one final reaper, and rechecks admission. Abandonment and
retirement drain the same bucket. Cleanup or reaper failure leaves the head committed, starts no
further source, and returns the publication's explicit restart-required activation outcome.

An unsafe advanced adapter must emit only its declared codec, use the activation-supplied dispatcher,
and submit the complete unregister driver before ingress becomes reachable. Raw receivers, permits,
source IDs, placements, origins, and publication coordinates never enter View authoring.

Prepared source order is deterministic by placement rank and stable key. Each Window maintains an
exact current source-to-rank index and a ready set populated only on empty-to-ready transitions.
Drain filters ready IDs through current membership and sorts only that ready subset; it never scans
all sources. Replacement/close removes exact ready membership before external reachability ends.

At the head swap, removed/changed sources become unreachable before physical cancellation,
unregister, callback drain, and owner quiescence. Ingress validates current membership before
payload decode. Activation failure/panic after commit cannot roll back: the binding is fenced,
partial registration closes, and sticky mode-neutral recovery is requested. Ambiguous activation is
never retried. A public activation error names the already-committed publication and does not claim
publication failure.

Window close fences and quiesces placement owners before Window Resource teardown. Timeout or
unregister uncertainty requests restart rather than pretending cancellation completed.

### Query and virtualization remain placement-local

Query observer liveness belongs to the placement and current Window publication; Query cache/fetch
state belongs to the resolved QueryClient/entry. Rendering reads the entry Entity, so revision
invalidation reaches only placements that read it. Two placements may resolve independent
Window-scoped clients.

Virtual-list geometry and membership also belong to a placement. Scrolling one occurrence targets
one placement; Entity state update may invalidate every occurrence. Neither Query nor virtualization
uses render cadence as lifetime.

### Retirement is forward-only and panic-isolated

Commit appends the old publication to pre-reserved retirement. Outside the head-swap critical
section, retirement removes old dependency/handler/source segments, unregisters code, releases
leases, applies code-free release batches, and destroys carriers under census accounting.

Failure or destructor panic keeps the new head, isolates remaining cleanup, poisons admission,
retains a named census blocker, and requests mode-neutral recovery. It never claims rollback. Window
close uses the same entry-gate, closed-head, quiescence, retirement, and Resource-scope ordering.

The composition root owns `Application` and every `WindowUiRuntime` under one strong lifetime anchor
to the same runtime accounting authority. The Window UI authority retains that anchor even if
`Application` drops first. Normal shutdown releases all UI products and receipts before the anchor;
abandonment first closes ordinary admission and clears heads, then panic-isolatedly destroys every
external product before releasing the anchor. Runtime-unavailable product leakage is not a normal
Drop protocol.

Each external product receipt registers a per-publication attribution inventory before the product
becomes reachable. A complete inventory names every exact Extension root generation retained by the
product; an incomplete inventory explicitly admits that an omitted origin may exist. Runtime
registration validates each claimed origin against owner ancestry and the live Extension ledger.
Products whose retained fields, provider provenance, static pointers, or drop paths have not been
exhaustively classified must remain incomplete. A complete inventory proof is non-cloneable and
single-use for the exact prepared publication and sibling product it audited. Carrier release and
per-publication index removal remain one panic-isolated retirement boundary.

Preparation derives the runtime-owned part of that inventory from the exact candidate's Entity
owners and observations, resolved Resource providers, Handler bindings, and Subscription source
activators. The inventory is bound to the runtime, Window, and candidate publication before it
crosses into `fret-ui`. The UI-side detached product then performs an exhaustive compile-backed
outer-field audit across the publication, tree, nodes, frame variants, and Window element state.
Only the sealed code-free class marks the inventory complete. Legacy typed state, legacy model or
application-wide bindings, static SVG byte pointers, diagnostics callsite pointers, and test
behavior trait objects remain incomplete and therefore fail closed.

Extension departure preflight treats any incomplete product as a global blocker. A complete product
is irrelevant to a disjoint departure. In the V1 baseline, a product intersecting a departing owner
generation causes the Extension transaction to return runtime `RestartRequired` before that owner
enters `Closing`; the public lifecycle maps it to `RecoveryRequired`. A root carrier, product count,
or attribution index alone is never evidence that the
departing owner reached zero. Only ADR 0337's later conditional coordinator may consume the private
all-Window retirement/reconstruction substrate and enable an intersecting in-process success path.

The conditional coordinator exposes this ordering through a private move-only pre-close batch. It
names every exact affected Window/publication, requires one runtime-validated retirement target and receipt
acknowledgement per product, and accepts only a sealed proof bound to the originating transaction,
revision, runtime, and target set. Runtime publication retirement removes the current head and
publication-local handlers, sources, dependencies, and placement owners while preserving the Window
scope's UI-managed enrollment and platform binding for later reconstruction. The transaction does
not begin departing owner close until the sealed proof is accepted and a subsequent poll crosses
the phase boundary. Any missing, duplicate, foreign, or cleanup-failed item remains restart-only;
the first runtime/UI fault wins. This is conditional substrate, not V1 ordinary publication
authority. Production code-free products can prove disjointness without enabling this path.

### Conditional structural reconstruction invariants

This contract applies only when ADR 0337's shared coordinator is enabled. It is not required to
close U9a's mandatory publication safety floor, U8a's public authoring contract, the public
Application lifecycle, first Window, or mandatory mode-neutral recovery. Conditional typestate names
and implementation progress are evidence recorded in the active workstream; the current cross-crate
regression route is an explicit `#[doc(hidden)] unsafe` runtime-bound owner-crate seam, not an
ordinary author/host capability. Its existence does not enable an intersecting Extension departure or
code-epoch rebuild through the supported safe V1 path.

Before any destructive boundary, one runtime-issued capability enumerates every managed Window in a
deterministic order and classifies it as affected, preserved, or absent. The participant validates
exact runtime head, sibling UI product, Window/Workspace attachment coordinate, platform binding,
source publication, and complete/incomplete attribution, then captures only code-free reconstruction
and eligible interaction data. Preparation consumes no retirement target and mutates no head,
product, enrollment, or platform binding. Missing, duplicate, stale, foreign, or ambiguous state,
or an unresolved `Active` IME disposition on an affected retirement target, rejects before
`Closing` and leaves every old Window coherent. Active IME on a preserved Window does not block an
unrelated reconstruction. After host commit/cancel, the coordinator prepares a fresh participant
and repeats the complete preflight.

The destructive phase revalidates the complete set before the first mutation. It retires every
affected current head and destroys all matching publication-local handlers, sources, dependencies,
placements, and sibling UI fields while preserving Window enrollment and platform binding. Cleanup
continues after the first failure, the first precise fault remains sticky, and no success proof is
produced from a partial batch. Only code-free descriptors may cross departing-owner close, graph
apply, or CodeEpoch advancement.

Reconstruction creates fresh placement and UI products from the new graph or epoch. It reserves every
fallible admission, map capacity, source permit, renderer target, and presentation obligation before
visibility changes. One exclusive commit publishes the complete replacement product/head set; no
dispatch, accessibility, text-input, renderer, or presentation observer may see a mixed managed-Window
set. Eligible interaction state applies only through a move-only patch bound to the exact source and
replacement coordinates. Unsupported, ambiguous, shared, or externally owned state resets or takes
the declared recovery path.

Conditional success requires an exact bijection between the runtime-issued affected, preserved, and
absent Window classification and the sibling `WindowUiRuntime` product store. Every affected or
preserved Window has exactly one correctly paired product, every absent Window has none, and extra,
missing, duplicate, or mispaired products reject the transition. Finalization releases all remaining
Entity pins under one owner-reap deferral, runs the final reaper, and then revalidates each owner and
dependency Entity at the exact revision recorded by the sealed render attempt. The sibling UI store's
exclusive authority remains held across the last complete UI validation and the same non-reentrant
runtime accept-and-commit operation; control cannot return to author code, ordinary host work, or
dispatch in between.

Finalization retains exact affected and preserved Entity/source liveness, cleanup authority, and the
complete managed-Window identity until the replacement set has passed UI validation, renderer/surface
presentation acknowledgement, and the final runtime check. No author callback, host operation, or
ordinary dispatch may run between the last validation and commit. Success disarms cleanup only after
the Extension transaction or epoch transition commits and dispatch reopens. Failure after `Closing`
never resumes old user code or claims rollback; it enters U10a's mode-neutral recovery handoff.

### Conditional Multi-Window epoch rebuild is coordinated

Window is the smallest UI visibility unit. A live-code coordinator may prepare several Window
publications, but dispatch and presentation remain closed while it swaps all heads and advances the
epoch at the runtime safe point. No callback observes a mixed set.

The exact Extension retirement batch is deliberately an internal stage of this coordinator rather
than a second publication authority. It cannot independently authorize owner close, reconstruct new
products, apply the full interaction snapshot, advance the epoch, or present a replacement. Unless
the complete ADR 0337 coordinator is enabled, an exact production Extension departure returns
runtime `RestartRequired` before `Closing` and then follows the public `RecoveryRequired` handoff.

Before the irreversible epoch boundary, any candidate failure preserves every old head. After patch
apply, failure to install the complete new set is restart-required, never old-code resumption.

### Ownership boundary

| Owner | Responsibility |
| --- | --- |
| `fret-runtime` | Publication IDs/head, placement/attempt validation, inactive handler/dependency/source segments, reachability, retirement/census |
| `fret-ui` | UI arena, detached build, sealed tree/state/membership products, inactive UI preparation, transaction orchestration |
| target hosts | OS input/target lifetime/redraw/present scheduling and transaction invocation; no independent UI head |
| ecosystem | View/RenderOnce/Entity/Resource policy only; no publication or registry authority |

Mutable host-owned `UiTree` truth and per-Window global runtime stores are replaced, not wrapped as
parallel compatibility heads.

## Relationship to Other ADRs

This ADR normatively follows ADRs 0327, 0334, and 0336 and formally amends:

- ADR 0335: placement attempts capture Resource resolution and missing-interest recovery.
- ADR 0339: Query observer liveness is placement/publication-owned.
- ADR 0341: pending handlers become reachable only through the Window head.
- ADR 0342: advanced phases stage products and never publish/release independently.
- ADR 0343: virtual products, membership, keep-alive, and geometry invalidation are placement facets.

It preserves GPUI-like Entity/View authoring while adding scoped observations, owner/epoch handler
accounting, recursively code-free products, and one complete Window visibility transaction.

## Consequences

### Positive

- One Entity renders correctly in several Windows without conflating state and occurrence.
- Failed builds preserve one complete previous Window.
- Tree, binding, handler, dependency, and membership agree on one generation.
- Safe points can retire complete old UI generations.
- Stateless components stay identity-free.

### Costs

- Mutable mounting, independent commits, host-owned tree truth, and generic element state require
  structural replacement.
- Candidate and old publication coexist until retirement.
- Interaction state requires detached patches/snapshots.
- Every dispatch, invalidation, and product consumer validates reachability.
- Post-commit source activation has explicit restart-only failure modes.

## Rejected Alternatives

- **Use EntityId as placement identity:** cannot represent multiple scopes or occurrences.
- **Swap each subsystem in order:** exposes mixed generations and requires impossible rollback.
- **Register handlers live and undo on failure:** unregister/drop is fallible and code-bearing.
- **Mutate current tree with an undo journal:** arbitrary user code, resources, indexes, and panics
  make a complete inverse harder than detached construction.
- **Make placements hold strong Entities:** hides ownership and blocks deterministic last release.
- **Encode publication in HandlerId:** conflates code identity with UI reachability.
- **Commit dependencies after tree:** creates a mixed tree/index interval and fallible commit work.
- **Keep multiple current heads and compare revisions:** detects disagreement but provides no
  linearization point.

## Risks and Mitigations

| Risk | Mitigation |
| --- | --- |
| Candidate preparation becomes expensive. | Reserve/normalize off the commit path and measure prepare separately from the constant-time swap. |
| Old and new products increase peak memory. | Bound candidate/retirement queues and expose per-Window retained-byte diagnostics. |
| Missing Resource retries storm. | Keep one newest placement interest per declaration/stamp and coalesce one retry. |
| Source activation partly succeeds. | Reserve all admission first, fence failures, never retry ambiguous activation, and request sticky restart. |
| Retirement panic strands code. | Isolate every carrier/release action, keep a ledger blocker, and retain the new head while restarting. |
| Cross-crate type-state leaks into authoring. | Seal and hide integration types; prohibit facade/prelude re-export. |

## Required Evidence

Baseline alignment requires reproducible evidence that items 1-10, 12-13, and 15 hold. Items 11 and
14 are conditional evidence required only if ADR 0337's in-process coordinator is enabled:

1. One Entity mounted twice in one/two Windows has independent placement Resources, Query/list
   products, subscriptions, and geometry invalidation; Entity update reaches all current readers.
2. Explicit strong-handle release destroys the Entity despite placement records and leaves no
   resurrection path.
3. Attempt ordering rejects superseded commits, duplicate placements, self-dependencies, stale
   scope stamps, and stale drafts.
4. Required missing preserves the old head, stores one code-free current interest, retries once for
   eligible provider commit, and ignores unrelated, rolled-back, repeated-stamp, detached, stale,
   and retired cases.
5. Failure injection at every build/prepare step leaves the old head fingerprint unchanged and
   cleans candidate products through isolated retirement.
6. Commit instrumentation proves one head swap and zero fallibility, allocation, callback,
   destructor, release, per-consumer loop, or map/set insertion.
7. Candidate handlers/sources reject before commit; old-only membership rejects immediately after;
   slot reuse cannot reach replacement code.
8. Inactive/retired dependencies never invalidate, and all current topology-dependent products
   report one matching publication ID.
9. Equal source identity/descriptors reuse one registration; changed descriptors replace it;
   partial admission starts none; activation/unregister failure follows the fenced restart contract.
10. Retirement/shutdown panic preserves the new/closed head, continues independent cleanup, names
    the blocker, and never reports rollback or false census zero.
11. Multi-Window epoch transactions expose no mixed head set to dispatch/presentation.
12. Ordinary republication restores only an eligible code-free interaction patch. Native restart
    and web reload restore only durable/checkpointed Resource data and explicit attachment
    reconstruction.
13. Ordinary interaction snapshot/patch tests apply the ordered focus fallback without crossing
    modal/inert boundaries; classify text, controlled-item, document, and semantics selection by
    their owners; clamp/reset scroll; distinguish semantics proxy from platform virtual cursor;
    reset enumerated transient state; reject stale Window/publication/placement coordinates; and
    retain no typed or callback-bearing payload.
14. Conditional structural-reconstruction tests restore only explicit migratable Resource data;
    wait for affected-Window active IME commit/cancel or take the bounded recovery path; prove that
    preserved-Window active IME does not block an unrelated retirement; reject affected or preserved
    attachment drift including A -> B -> A ABA before the next irreversible operation; reprepare
    after host IME resolution; prove the exact affected/preserved/absent Window-to-UI-product
    bijection with no extra, missing, duplicate, or mispaired product; release final Entity pins under
    one reaper deferral and revalidate exact sealed owner/dependency revisions afterward; retain
    exclusive sibling-UI authority through the last validation and same non-reentrant accept/commit;
    and expose no mixed managed-Window head or presentation set.
15. Source policy finds no independent UI current/building head, live render-time registration,
    manual notify correctness path, generic retained typed state, or host-owned mutable UI truth.
