# ADR 0335: Scoped Resources and Transactional Extensions

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "partially-aligned",
  "vnext_contract_domains": [
    "scoped-resources",
    "transactional-extensions"
  ],
  "supersedes": [
    "0016",
    "0031",
    "0051",
    "0111",
    "0187",
    "0223",
    "0319"
  ],
  "amends": [
    "0013",
    "0065",
    "0112",
    "0326"
  ],
  "amended_by": [
    "0344"
  ]
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Partially aligned

Date: 2026-07-12

Last amended: 2026-08-08

Decision owner: scoped ambient/shared state, Resource observation and migration, Extension manifests,
ExtensionPoints, contribution ownership, and install/replace/uninstall visibility.

Implementation status is maintained only in
[`IMPLEMENTATION_ALIGNMENT.md`](IMPLEMENTATION_ALIGNMENT.md). Execution state belongs to the
[active plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) and
[workstream](../workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json).

## Context

Raw type-indexed globals, mutable Plugin registrars, installer callbacks, Models, service
registries, and element-local state provide neither explicit App/Workspace/Window lifetime nor
complete contribution ownership. They make ordinary replacement ambiguous and can retain old typed
values, callbacks, futures, or drop glue across structural live-code rebuilds.

vNext separates independently owned dynamic state from ambient state:

- `Entity<T>` is dynamic identity under ADR 0334.
- `Resource` is a stable declaration resolved through an explicit lifetime scope.

It replaces imperative Plugin installation with an inert, attributable Extension graph.

## Decision

### Resource scopes and resolution

The runtime has three distinct generational scopes:

- **App**: process/runtime-wide services and shared state.
- **Workspace**: state shared by one connected group of Windows and Entities.
- **Window**: state bound to one target Window lifetime.

Each scope has a generational `ScopeId`, owner, open/closing/closed lifecycle, and explicit
attachment edges. Resolution is:

```text
Window -> attached Workspace, if any -> App
Workspace -> App
App -> App only
```

A detached Window resolves Window then App. Window and Workspace lifetimes remain independent.
Every Window scope has a monotonic resolution stamp; attach, detach, and reattach advance it even
when a particular lookup result would not change. A candidate prepared under a stale stamp cannot
publish.

Teardown is deterministic and descendants-first. Resource destruction remains destructive when a
`Drop` panics: other entries receive one teardown attempt, the provider remains poisoned, and no
zero proof is issued. Structural cleanup may resume, but it cannot erase the poison.

### Stable Resource identity

Every Resource declaration defines:

```text
stable ResourceId
schema name and version
allowed scope kinds
snapshot/migration policy
provider authority
```

An installed slot adds its exact Scope generation, owner, monotonic revision, typed epoch-local
value, and code-carrier record. `ResourceId` identifies a scoped slot, not a reference-counted
object. Multiple same-typed values require distinct declarations or Entities. `TypeId` may be an
active-epoch index but never a persisted or cross-epoch identity.

Only Runtime and Extension owners may provide Resources. Entity and Resource-scope owners are
consumers, not provider authorities. Provision validates origin, declaration, scope, type, and
duplicates before ownership transfers; rejection returns the original value and reason.

### Required, optional, and missing observation

Required lookup yields a typed value or a structured missing/closed/schema error. It never creates
a default. Optional lookup yields absence when no eligible provider exists; that absence is an
observed resolution outcome, so a nearer provider appearing or disappearing invalidates the
consumer.

A successful lookup records the exact declaration, resolved Scope and generation, slot revision,
and resolution stamp against the current placement attempt. Mutation invalidates only current
placements that published the affected observation; shadowing invalidates only those whose
resolution changes.

Required `Missing` has a separate recovery contract:

1. Before rejecting the attempt, the runtime records a **code-free unsatisfied lookup interest**.
2. Its identity includes placement lifetime/generation, Resource declaration, lookup-start scope,
   and scope-resolution stamp.
3. It is scheduling state, not a dependency product. The failed candidate publishes nothing and
   never replaces the current Window head.
4. Only the newest outcome for one `(placement, Resource declaration)` remains. A successful
   lookup, newer failed attempt, placement detach, owner close, scope rebind, or Window retirement
   replaces or clears it.
5. After a provider installation or Resource-graph change commits, the runtime resolves affected
   interests against eligible ancestor scopes and schedules each still-current placement at most
   once.
6. Unrelated scopes, rolled-back Extension transactions, stale placement generations, retired
   Windows, and unchanged resolution stamps schedule nothing. Repeated failure at the same stamp is
   deduplicated.
7. A retry creates a new monotonic attempt; it never promotes the failed attempt or modifies the
   existing head.

Nested `RenderOnce` components record into the enclosing placement attempt and gain no hidden
observation identity.

### Resource mutation

Resource mutation is one checked scope-aware transaction:

1. resolve and validate the exact slot and generation;
2. acquire one checked update lease;
3. run mutation without exposing store internals;
4. restore borrow/store invariants before propagating unwind;
5. advance the revision only after successful mutation;
6. publish one coalesced invalidation after the value is back in the store.

Same-slot reentry, read-during-write, write-during-read, stale scope, and closing scope fail
deterministically in every build mode. There is no parallel manual-notification path.

### Cross-epoch Resource state

Only these forms may cross a code epoch:

- a sealed kernel-owned code-free value;
- versioned bytes produced before teardown;
- a versioned code-free DTO with an explicit schema.

Snapshots may identify Resource, schema, scope, and allowed attachment data, but never retain typed
pointers, Rust layout, `TypeId`, vtables, callbacks, futures, closures, allocator ownership, or
old-epoch drop glue. Old typed values are destroyed before patch application. New code validates
origin and schema, then reconstructs a new typed value. Origin is revalidated after decode and
before publication.

Snapshotting is a runtime-private, single-use batch operation coordinated by ADRs 0336 and 0337;
per-slot serialization is not itself a safe point or patch transaction.

### Extension descriptors and points

An Extension manifest declares stable identity and version, compatibility constraints,
dependencies, Resource providers, typed ExtensionPoint contributions, all executable/work owners,
and uninstall/replacement/migration policy.

The registrar is an inert staged-data builder. Framework APIs grant it no access to mutable live
application state, live Resources, hosts, renderers, registries, executors, source activation, or
publication. It may declare code-free descriptors and owner-bound factory/handler references.
Trusted Rust staging code can still call ambient process APIs independently; doing so violates the
Extension contract and is not made transactional by Fret.

Each `ExtensionPoint<T>` has a stable ID and schema, allowed scopes, explicit cardinality, ordering,
and owner rules:

- **exclusive**: zero or one active provider; conflict rejects the graph;
- **multi-provider**: one deterministic total order, such as dependency topology, declared
  priority, then stable Extension ID.

Insertion order, map iteration, discovery order, and thread scheduling never determine visibility.
Live contribution snapshots contain only code-free descriptors and generational registry IDs.

### Third-party authoring boundary and managed sessions

The twelve ordinary nouns remain at the `fret` root. Their supporting author APIs live only in
focused `fret::resource` and `fret::extension` modules; there is no Extension prelude, mutable
Application escape, or second installer doctrine. One `Extension::builder(...)` family is the
ordinary entry to manifest construction, inert declarations, and final staging. Raw scope IDs,
owners, epochs, registrars, ledgers, tickets, dispatchers, and activation registries remain owner-
crate integration machinery.

Contribution identity is local to its provider Extension. The stable graph identity is
`(ExtensionId, LocalContributionKey)`, so independent Extensions never coordinate one global
contribution namespace. Duplicate local keys within one Extension fail staging. `ResourceId` and
`ExtensionPointId` remain globally stable declaration identities because consumers resolve those
contracts across providers.

An executable declaration returns a typed, move-only `DeclaredSlot<K>` bound to the builder,
Extension identity, and local contribution key. Commit maps it to an `ActivationSlot<K>` bound to the
exact new owner origin and graph revision. Post-commit activation consumes that exact slot instead of
repeating a raw contribution ID or capability kind. It is single-use and cannot activate another
kind, provider, or replacement generation. A per-scope factory slot is consumed once to install the
factory; it is not consumed again for every scope instance. Executable code remains in the counted
owner registry and never enters the code-free committed snapshot.

Every internal commit has a runtime-enforced activation disposition recorded in the ledger/session,
not only in a caller-owned RAII value. The public builder/install path consumes the raw commit
internally. Slots are required by default; optional activation and its skip policy must be declared
as code-free staged data before commit. Every active generation still receives the runtime-owned
root session described below. A pure-data Extension has an empty root session and no author-facing
activation slot or callback ceremony. Ordinary admission for a new generation remains closed until
every required slot is activated and every optional slot is activated or skipped under its declared
policy. Dropping, forgetting, holding across a driver turn, or never polling an internal commit
cannot erase its pending ledger state; an unresolved deadline produces the exact recovery
disposition. `#[must_use]` diagnostics may supplement this state machine but are not the safety
mechanism.

The runtime clock, not an author-returned error variant, owns deadline classification. The ledger
checks the exact generation before author code begins and again at the captured callback terminal
instant before cleanup chooses a recovery reason. A callback that returns success, an author error,
or a panic after the deadline receives the runtime-owned deadline disposition; an author cannot
forge that disposition by constructing a similarly named error before the deadline. The original
author error remains observable and an original panic still resumes, but neither can rewrite the
sticky runtime recovery reason.

The runtime owns one root `ExtensionSession` per active generation. It obtains approved scheduler
and declared source capabilities from the unified Application lifecycle, retains every activated
Task and Subscription handle, and automatically fences admission, cancels, acknowledges quiescence,
and destroys the root session during replacement, uninstall, or runtime shutdown. Closing a scope
destroys only child sessions bound to that exact `ScopeId`; it never cancels the root session or
siblings for other scopes. Sessions reuse the ordinary owner/epoch/census machinery; they are not a
parallel task executor, subscription registry, or raw platform escape.

An Extension Subscription carries only code-free source payloads across turns. Its decoder and
callback remain in one exact owner/epoch-counted route. A decoder or callback panic records the
exact `(ExtensionId, LocalContributionKey, SubscriptionId)` target and distinct bounded phase before the
original panic resumes. Diagnostics retain neither payload bytes nor author panic text, and the
failed route plus active execution remain census blockers for supervised recovery.

Explicit Task or Subscription cancellation always reaches the underlying operation. Dropping an
ordinary handle also requests cancellation, while a handle returned during Extension activation is
an observation of work retained by the exact root session. Dropping that observation does not detach
or cancel session-owned work. Natural completion may release the session retention without rewriting
the completed outcome as cancellation. Replacement, uninstall, and scope close request exact
cancellation before destroying the owning session. Terminal runtime shutdown first detaches every
session and its admission index, then drains and cancels the complete Task and Subscription
registries while their accounting authority is still alive; no Extension admission can occur after
that detach.

Views and stateless components observe ExtensionPoints through placement-scoped, framework-
controlled decode operations. Closure scope alone is not a lifetime proof: the operation must either
lower the decoded value synchronously into the current counted frame, project it into a sealed
code-free product, or atomically transfer the value and exact provider lease into an owner-attributed
carrier. The ordinary facade cannot return a raw decoded `T` or an owning
`DecodedExtensionPoint<T>` without such a carrier. Deliberately leaking or cloning through ambient
side effects violates the same Extension contract as staging-time process side effects and is never
accepted as safe-point evidence.

The observed contribution stamp includes provider origin/generation, local key, payload/schema
revision or stable digest, deterministic order, exact Scope generation, and resolution stamp.
Install, replacement, uninstall, payload change, order change, and scope change invalidate only
placements whose visible stamp changed. A known point with no visible providers is an observed empty
set and invalidates when a provider appears; an unknown or schema-conflicting point is a structured
author error, not an empty set.

`EachWorkspace` and `EachWindow` provider declarations mean one runtime-managed child session for
every current and future matching scope generation. They do not clone one staged typed value. The
provider factory is owner-bound executable code activated after graph commit; each child session is
fenced by both the Extension generation and exact generational scope. A code-free reverse index maps
each ScopeId to its child owner. Closing either side stops that child's admission, cancels owned work,
proves quiescence, and then destroys the instance before removing the index entry. Current-scope
factory failure during post-commit activation requires recovery. Future-scope factory failure rejects
that scope's pre-publication open and preserves existing scopes; a cleanup, accounting, or owner
poison while doing so escalates to recovery. Exact-key Workspace and Window targets remain available
when one named scope is intended.

An in-process Extension replacement requires a strictly advancing declared version and follows
manifest compatibility constraints. A same-version source rebuild enters the U10b code-epoch
coordinator when eligible or U11a supervised restart; a new Extension owner generation alone is not
live-code authority. A schema-incompatible Resource or ExtensionPoint change uses a new stable
declaration ID or an explicit migration; runtime generation advance is not schema compatibility.

The incoming manifest also declares exactly one replacement disposition for the installed
generation. The low-level runtime manifest constructor defaults to `Reject`; the final third-party
builder requires an explicit choice before it can produce an in-process replacement artifact:

- **Reject** returns the incoming Extension unchanged before allocating an opening session, closing
  ordinary admission, or touching the installed graph, owner, Resources, work, or revision.
- **Reset** validates the complete incoming graph, then performs the destructive transaction above.
  No old typed or code-free state crosses the boundary. The new generation starts only from its
  staged declarations, and any failure after owner close requires recovery rather than rollback.
- **Migrate** validates the complete graph and every declared migration route, reserves the opening
  session, and closes ordinary admission reversibly. While the installed owner is still open, one
  runtime-owned batch captures all allowed state into versioned code-free payloads and binds every
  move-only token to that exact replacement transaction. A validation or codec error that restores
  every source slot abandons the batch and reopens the old generation; panic, accounting failure, or
  inability to restore source state requires recovery. Only a sealed batch permits owner close.
  After old work is cancelled and quiescent, old typed values are destroyed and zero census is
  proven before graph swap. New-generation decode consumes each token at most once; decode,
  publication, or activation failure after close requires recovery and never resurrects old state.

`Migrate` never transfers a Task, Subscription, handler, callback, future, driver, decoded provider
lease, typed handle, or old allocator ownership. Missing migration support is a normal pre-close
rejection, never an implicit downgrade to `Reset`. A batch cannot clone, serialize itself as a new
batch, release an individual replayable token, restore into another transaction, or remain live
after its replacement reaches a terminal disposition.

A rejection result returns staged Extensions only while the transaction remains before destructive
owner close. After old owner teardown starts, decoded or admitted opening values remain
runtime-owned, are destroyed under one deferred-reaper boundary, and the restart outcome exposes an
empty retry set. The runtime ledger, not caller RAII, owns the transaction's terminal disposition:
the public wait handle carries only an opaque transaction identity and owns no close guard, runtime
reference, user value, or executable carrier. Replace and uninstall receive one runtime-owned
finite deadline exposed through `Application::next_quiescence_deadline()`. This deadline has
ledger-owned policy independent of the optionally unbounded owner-quiescence timeout; disabled or
unrepresentable durations normalize to a finite runtime default. Every official native or web
event-loop turn must merge that instant into its `ControlFlow`; delayed Dispatcher callbacks are
only wake hints and are not the deadline authority. Dropping, forgetting, or never polling the
handle therefore leaves only ledger-owned state; the runtime driver expires it, observes owner
quiescence first so an exact Task or Subscription timeout remains the sticky first fault, and then
destroys every opening Resource and codec under one no-reap batch. Runtime shutdown drains the same
ledger before owner/census teardown. Fresh install remains synchronously driven and does not create
an otherwise unused departure deadline.

Migration executable code is split by generation rather than retained in the code-free Extension
graph. The departing generation's encoder lives in its exact owner/epoch code registry until
reversible capture has restored every source slot and sealed the batch. The incoming decoder is
admitted as an opening-owner `CodeRegistry` carrier before ordinary admission closes and remains
counted across pending quiescence. The live graph retains only owned schema-route metadata. A clean
pre-close rejection unregisters the incoming codec without reaping and returns it with the staged
Resource; commit transfers that same carrier into the runtime codec registry. Scope close, owner
teardown, uninstall, and runtime shutdown remove the matching registry entry and destroy it through
the same panic-isolated carrier batch as the Resource value.

`Migrate` has a distinct reversible capture boundary. It must not be implemented by inserting a
snapshot step into the generic destructive transaction after owner close:

```mermaid
flowchart LR
    A[Validate graph, exact scopes, routes, and codecs] --> B[Reserve opening owner]
    B --> C[Close ordinary admission; old owner remains Open]
    C --> D[Capture each source and restore its exact live slot]
    D --> E[Seal one move-only batch]
    E --> F[Close departing owner]
    F --> G[Cancel, quiesce, destroy old typed state]
    G --> H[Prove old owner census zero]
    H --> I[Consume tokens once with opening-owner decoders]
    I --> J[Atomic Resource and graph publication]
```

An ordinary route or codec error before `E` restores every source, abandons the partial batch,
cleans the opening owner, and explicitly finishes the admission guard so the installed generation
remains usable. Panic, restore failure, or accounting uncertainty at that boundary requires
recovery. Only `SealedResourceMigrationBatch` authorizes `F`; a boolean flag or a replayable public
`ResourceSnapshot` is not an equivalent proof.

```mermaid
flowchart LR
    A[Inert builder declarations] --> B[Validated code-free graph]
    B --> C[Atomic commit and new owner generation]
    C --> D[Runtime-managed ExtensionSession]
    D --> E[Consume typed activation slots]
    E --> O[Resolve required slots and open admission]
    O --> F[Owned Tasks, Subscriptions, handlers, and scope sessions]
    F --> G[Close admission, cancel, quiesce, destroy]
```

### Stage, validate, then expose

Installation and replacement construct a complete staged graph. Validation covers dependency
cycles and versions, Resource scope/schema/ownership, ExtensionPoint cardinality/order,
contribution identity conflicts, owner coverage, migration availability, target restrictions, and
an infallible code-free live representation. Failure discards staging and changes no live state.

Staging and runtime admission are distinct ownership states. A staged Resource value is caller-owned
while the registrar and graph validator are inert. After every opening owner is reserved and
validated, but before ordinary admission closes, the transaction moves each value into one
opening-owner `TypedState` carrier. That exact value-plus-lease pair survives pending quiescence and
becomes the installed Resource carrier on commit. A pre-close rejection returns the original value
only after a no-reap unregister succeeds; accounting uncertainty is recovery-required. This same
opening-owner admission rule applies to the declared migration codec and future decoder outputs,
preventing a pending transaction from retaining either uncounted executable code or an uncounted
typed value.

A fresh install without a departing owner may atomically publish a validated snapshot and then open
its owner. `Reset` replacement and uninstall are destructive transactions after their pre-close
validation; `Migrate` additionally requires the reversible capture-and-seal flow above before this
sequence begins:

```mermaid
flowchart LR
    A[Stage complete graph] --> B[Validate]
    B --> C[Runtime safe point]
    C --> D[Close departing owner]
    D --> E[Cancel and unregister owned work]
    E --> F[Quiescence proof]
    F --> G[Snapshot allowed data]
    G --> H[Reverse-topology drop and zero census]
    H --> I[Infallible contribution swap]
    I --> J[Open new owner]
    J --> K[Post-commit activation]
```

Before close, failure leaves the old graph active. After close, timeout, unregister uncertainty,
drop panic, nonzero census, activation failure, or any poison requires controlled restart; the
runtime never claims to roll back cancellation or external unregistration. Fallible external work
starts only after commit as owner-bound Tasks or Subscriptions.

External Window UI products require the all-Window epoch barrier amended by ADR 0344. A fresh install
has no departing owner and may proceed. A validated replacement, uninstall, or cascade with any
outstanding unattributed Window UI product retirement obligation records the departing IDs and
outstanding product count, keeps the old graph and owners open, closes ordinary admission, and
requires supervised restart. The global count is conservative admission evidence, not proof that
any particular Extension owner reached zero.

When every intersecting product is exactly attributed, one runtime-issued retirement proof may
permit destructive owner close and graph apply, but it is not transaction success. The runtime must
retain `ExtensionClosing`, the close guard, and a code-free pending commit until one originating
reconstruction proof accounts for a replacement publication for every retired Window. Opening
activation sessions and their deadlines begin only after that proof; request loss, deadline expiry,
foreign proof, panic, or shutdown stays fail-closed under the first restart fault. The private UI
participant now revalidates every managed Window before the first mutation, retires the exact subset
in deterministic `ScopeKey` order, destroys every matching sibling product through panic-isolated
cleanup, and seals the retirement proof only after the complete target set succeeds. Cleanup
continues after the first failure so later old products do not remain reachable, while the first
precise fault remains sticky. Successful retirement retains only code-free Window reconstruction
descriptors, crosses owner close and graph apply, and binds the originating runtime reconstruction
request. The runtime now derives a private, transaction-bound publication admission from each
move-only reconstruction target. It validates the exact runtime, graph revision, Window, source
publication, live transaction expectation, preserved Window enrollment/platform binding, absent
old head, and matching draft/render attempt before allowing the post-apply graph or Resource state
to be observed. Ordinary publication and dispatch remain closed. A successful preparation now pairs
an owned detached UI build with an inactive runtime publication candidate under one exact cleanup
guard and without retaining an `Application` borrow, so multiple Window candidates may coexist
without publishing a head or activating a source. Handler sealing, runtime preparation, and
retention registration all own UI-first rollback. A mutation-after failure that has already inserted
the root carrier, Extension carriers, or product-index row destroys the sibling UI fields before
rolling those accounting mutations back.

The paired candidate executes an explicit owner-reap checkpoint after preparation and again after
retention registration. Only the exact target-derived guard may run it while `ExtensionClosing`.
Its owner-reap deferral is released before the generic reconstruction barrier, so an Entity owner
reaped because a UI field released the final handle can record its precise fault first. Relative
depth restoration preserves a nested deferral created by user Drop. Checkpoint failure leaves every
head absent and destroys both inactive halves; it cannot publish, activate, acknowledge, or prove
success.

After registration, the inactive UI epoch candidate owns the sibling product and runtime wrapper
together. Abort destroys every code-bearing UI field first, consumes the move-only cleanup request
and receipt, removes the root and Extension carriers plus product-index row, and only then
clean-aborts the runtime candidate. Candidate Drop follows the same fail-closed order. Batch cleanup
continues through later candidates after one sibling destructor fails, preserving the first precise
UI, carrier, or reaper fault. Before cleanup finishes, request or receipt loss fences the exact
retention, wrapper loss leaves it counted, and carrier or index failure preserves the blocker while
poisoning accounting. Once cleanup has released those carriers and the index row, losing the returned
proof cannot recreate them; wrapper Drop then records the generic reconstruction failure. A
runtime-owned code-free pending slot preserves the first restart reason across runtime-gate borrow
contention and flushes it before the next gate observation. A clean earlier abort likewise waits for
a later precise candidate fault.

Every checked-out target participates in one transaction identity:
request abandonment, retained participant failure, or an earlier clean candidate failure defers the
generic reconstruction fault until all checked-out targets have finished, so a later Handler or
Subscription, UI-field, carrier, or reaper cleanup fault can remain first. A failed batch cannot
accept or seal a success proof.
One pristine retirement request may issue exactly one all-Window participant. After graph apply,
that move-only participant consumes the exact reconstruction request into one bound batch; only the
bound batch may seal a production reconstruction proof. Successful seal consumes both capabilities,
so a stale participant cannot later replace the committed outcome with a generic reconstruction
fault. An unbound-request seal exists only inside runtime tests and is not an integration path.
Drafts, render attempts, pending declarations, and prepared runtime candidates share one exact
cleanup barrier; closing the draft seals declaration admission before another code carrier can be
registered, and fallible rejection returns the original user values. The infallible assertion path
uses one outer owner-reap deferral for all rejected Handler/Subscription siblings, isolates each
destructor, and runs at most one final reaper only after every sibling releases; a destructor or
reaper fault enters the same precise first-fault order. This closes owned inactive sibling
construction and its complete failure cleanup, not the final all-Window success proof. The
code-free reconstruction snapshot now maps a source View occurrence to a replacement placement only
through one exact `GlobalElementId + EntityId` match; the candidate receives a new placement ID, and
missing, changed-Entity, duplicate, or ambiguous mappings reset that interaction target. The
participant has one consuming precommit transition only after its code-free retirement descriptors
and paired inactive candidates both match the exact runtime target count. Partial preparation
consumes and aborts the batch fail-closed. The complete move-only set may next enter one exact
batch admission that revalidates every reconstruction capability, source origin, and platform
Window, then reserves every send/local executor permit before any activator or managed
Subscription registration runs. After UI-map capacity and key disjointness are preflighted, one
exclusive runtime-store reservation spans insertion of every sibling product and an allocation-free
multi-Window head swap. Safe observers therefore see either no replacement products/heads or the
complete replacement set; unrelated Window products and heads remain unchanged. The resulting
published typestate can now consume the exact admitted source batch while `ExtensionClosing`
remains active. Every source revalidates its committed head, reconstruction identity, platform
Window, origin, and prepared metadata before consuming a sealed source-bound registration token.
The token also owns the exact source ID, original activator, and pre-reserved executor permit, so
there is no crate-wide raw `ExtensionClosing` registration seam and a managed Subscription cannot
be detached from its Window reverse-index entry. Activation follows the already-frozen
placement-rank/key order across the complete Window batch. A middle failure makes the failed and
earlier started sources cancellation-reachable, removes every unstarted source, releases all unused
permits before one final owner reaper, preserves a more precise cleanup/reaper fault over the
generic placement restart, and never rolls back a committed head or UI product. After that final
reaper, the transaction revalidates every committed Window member plus the exact active source set;
any gate, transaction, head, platform, or source-state mismatch cancels all started sources and
returns restart-required instead of producing an activated success state. A source-free batch
requires neither execution ports nor a platform lookup during this phase. Complete activation
returns a distinct kernel-ready typestate whose consuming production transition repeats complete
UI/runtime liveness validation before taking any target, acknowledges every candidate, seals the
originating proof, and keeps proof/source/barrier cleanup authority armed inside the same consuming
runtime call until the exact Extension transaction accepts it. Dropping any post-commit typestate
before that acceptance leaves committed visibility in place and fails reconstruction closed. This
closes batch-wide managed Subscription
registration, source activation, and guarded reconstruction proof acceptance, not the complete
interaction patch, host presentation, durable lifetime authority beyond the immediate
acknowledgement boundary, or final epoch coordination. Exact intersections therefore remain
supervised-restart-only.

Every Resource, handler, Task, Subscription, command, keymap, menu, panel, factory, and registry
entry identifies its Extension owner and epoch. Removal rejects active dependents unless an
explicit cascade is requested. Cascade closes in reverse dependency order and opens in forward
order, using stable Extension ID for ties.

Panel, menu, command, keymap, and similar graph contributions are code-free descriptors. They may
refer to owner-bound generational handler/factory IDs but never retain closures or trait objects.

### Entity versus Resource

Use Entity for independently owned dynamic identity, strong/weak handles, last-owner release,
documents, editors, and stateful child Views. Use Resource for ambient services or environment that
is scope-shadowed, Extension-provided, or deliberately migratable. Neither is a substitute for the
other.

## Supersession and Amendment

This ADR supersedes the Plugin/installer, global observation, app integration, and state-lane
decisions listed in metadata. ADRs 0334, 0336, and 0338 own dynamic identity, code lifetime, and
package/host topology.

ADR 0344 amends observation visibility: observations belong to placement attempts, Window scope
attachment is guarded by a resolution stamp, and dependencies activate with the same
`WindowPublicationId` as UI products.

This ADR amends ADR 0013 by separating Workspace/Window scope and making panel contributions
Extension-owned; ADR 0065 by making icon packs deterministic contributions; ADR 0112 by making
asset caches scoped Resources; and ADR 0326 by making Query clients optional scoped Resources with
owner-bound work.

## Consequences

### Positive

- Scope, override, observation, teardown, and migration are explicit.
- Failed installation cannot leave half-visible contributions.
- Replacement makes no false rollback claim after destructive close.
- Every global contribution has deterministic ownership and removal.
- Official and third-party Extensions use one boundary.

### Costs

- Globals, Plugin registrars, bootstrap installers, and service registries require breaking
  migration.
- Stable IDs and schemas require governance.
- Quiescence failures become restart-level outcomes.
- Imperative setup callbacks must become owned post-commit work.

## Rejected Alternatives

- **Rename Plugin but keep mutable application access:** preserves partial installation and
  unattributed side effects.
- **Use `TypeId` as Resource identity:** cannot support stable scopes, snapshots, or migration.
- **Make Resources reference-counted Models:** conflates ambient scope with dynamic identity.
- **Swap the live graph before old-owner quiescence:** can expose duplicate external sources and
  leaves no honest recovery.
- **Expose spawn or I/O through the registrar:** makes validation observable and non-atomic.
- **Keep installer functions beside Extensions:** prevents complete contribution attribution.
- **Expose raw registrar, commit, ticket, or dispatcher types as the third-party API:** leaks owner-
  crate sequencing and lets authors omit mandatory activation disposition.
- **Use a global `ContributionId` namespace:** requires unrelated Extension ecosystems to coordinate
  identities that are meaningful only within one provider.
- **Rely on `#[must_use]` for activation safety:** a lint cannot close or recover a committed graph
  whose executable declarations were forgotten.
- **Treat closure-scoped decode as sufficient attribution:** a callback can clone or leak a decoded
  value; safe framework output must lower, project code-free data, or transfer value plus lease.
- **Implement `EachWindow` by cloning one staged typed value:** gives scope instances ambiguous
  ownership, drop order, and code-epoch attribution.

## Risks and Mitigations

| Risk | Mitigation |
| --- | --- |
| Missing-interest retries form a loop. | Deduplicate by placement, declaration, and resolution stamp; coalesce scheduling. |
| Scope rebind publishes stale reads. | Capture and validate the monotonic Window resolution stamp during prepare. |
| Extension close becomes unrecoverable. | Perform complete validation before close and use supervised restart after the destructive boundary. |
| Migration retains old Rust code. | Permit only sealed data or versioned bytes/DTOs and require old typed values to reach census zero. |
| Contribution order varies by discovery. | Define a total order independent of insertion and map iteration. |
| A committed executable declaration is never activated. | Keep required slot state in the runtime ledger, hold admission closed, and enforce a bounded terminal disposition independent of caller RAII. |
| Per-scope providers outlive either owner. | Fence child sessions by both Extension generation and exact ScopeId, then cancel and quiesce on either close. |
| UI retains decoded provider values. | Permit only synchronous counted-frame lowering, sealed code-free projection, or atomic value-plus-lease transfer to an attributed carrier. |

## Required Evidence

Alignment requires reproducible evidence that:

1. App, Workspace, and Window resolution, shadowing, detach/reattach, generation ABA, and
   descendants-first teardown are deterministic.
2. Required missing, optional absence, exact slot revision, and nearer-provider changes invalidate
   only the affected current placements.
3. A missing required Resource records exactly one current code-free interest; eligible provider
   commit schedules one new attempt, while stale, unrelated, rolled-back, detached, and retired
   cases schedule none.
4. Mutation reentry, stale leases, panic restoration, rejected-value ownership, provider-drop
   panic, and poison behavior preserve runtime invariants.
5. Snapshot/restore rejects old typed values, stale owners, schema drift, duplicate replay, and
   post-decode origin changes.
6. Extension staging is side-effect-free through framework APIs, graph ordering is deterministic,
   and every validation failure leaves the live fingerprint unchanged.
7. Replacement/uninstall proves close, unregister, callback drain, quiescence, reverse drop, and
   zero census; every post-close failure requests restart without reporting rollback.
8. Every active contribution and work carrier is owner/epoch attributable, and successful removal
   leaves no residue beyond monotonic diagnostics.
9. A facade-only consumer declares Resources, ExtensionPoints, and one Extension through the focused
   support modules without importing `fret-runtime`, Application, ScopeId, registrar, ledger, ticket,
   dispatcher, owner, or epoch types.
10. Two Extensions may reuse one local contribution key, while a duplicate key within one Extension
    fails staging with the provider identity named.
11. Commit maps builder-bound declared slots to single-use kind/provider/generation-safe activation
    slots. Required pending state survives Drop, `mem::forget`, cross-driver-turn holding, and a
    never-polled caller; it keeps admission closed and reaches a bounded recovery disposition. A
    pure-data Extension keeps an empty runtime root session without an author activation ritual, and
    optional skip is staged policy. Entry, success, author-error, and panic terminals all consult the
    runtime-owned deadline; an author-synthesized deadline error cannot choose recovery.
12. The root session and exact-scope child sessions retain and cancel only their own Task and
    Subscription handles, acknowledge quiescence, and leave the exact owner census at zero without
    one scope close cancelling sibling or App work. Dropping a public observation handle does not
    cancel session-owned work, natural completion remains completed, and runtime shutdown destroys
    session retention before registry/accounting teardown.
13. View and Component ExtensionPoint observations invalidate on provider generation, local key,
    payload/schema revision, order, Scope generation, and resolution stamp. A known empty point is
    observable; an unknown point is an error. Decoded values either lower in a counted frame, project
    sealed code-free data, or move with their lease into an attributed carrier.
14. `EachWorkspace` and `EachWindow` consume one factory activation slot and create one child session
    for every current and future matching scope generation. Current-scope activation failure enters
    recovery; future-scope failure rejects that scope before publication; scope and Extension close
    tear down exact instances without residue or double-drop.
15. Package-only third-party Extension evidence covers conflict, activation, replacement, and
    uninstall without a mutable Application or owner-crate escape hatch. Normal replace/uninstall
    evidence is accepted only after exact UI-product attribution, retirement, and one sealed
    all-Window reconstruction proof. Before the production UI continuation can produce that proof,
    the current conservative path remains restart-only.
16. In-process replacement rejects same-version and downgrade transactions. A same-version source
    rebuild reaches only the code-epoch coordinator or supervised restart.
17. `Reject`, missing migration support, and a clean migration encoder failure return the incoming
    Extension before destructive owner close and preserve the exact graph, revision, Resources,
    work, and owner state. `Reset` transfers no state. `Migrate` seals one transaction-bound batch
    before owner close, cannot clone or replay a token, destroys all old typed values before decode,
    and treats every post-close decode/publication/activation failure as recovery-required with no
    caller-owned retry Extension.
18. Migration encoders and decoders are exact owner/epoch `CodeRegistry` carriers, never callbacks in
    the code-free graph. Incoming codecs are counted before a transaction may remain pending, clean
    pre-close rejection returns them without residue, commit transfers the same carrier, and scope,
    owner, uninstall, and shutdown teardown destroy each registered codec exactly once.
19. Replacement transaction state and its deadline are runtime-ledger-owned. Dropping, forgetting,
    or never polling the public wait handle reaches one bounded abandonment/recovery disposition,
    releases opening carriers as one no-reap batch, and cannot leave the runtime indefinitely in
    `ExtensionClosing`. The deadline remains finite even when owner quiescence is configured as
    unbounded or its duration cannot be represented by the host clock. Official native and web
    hosts consume it directly when selecting event-loop `ControlFlow`; Dispatcher delayed callbacks
    cannot substitute for this host boundary.
20. Extension Subscription decode errors retire normally with exact attribution. Decoder and
    callback panics record distinct bounded phases for the exact Extension, contribution, and
    Subscription, preserve the original panic and sticky restart reason, and keep both the route and
    active execution counted.
