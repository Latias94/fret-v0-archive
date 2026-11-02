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

Last amended: 2026-11-02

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

Only Runtime and Extension owners may provide Resources, and each declaration names one exact
provider authority: the Runtime root or one exact `ExtensionId`. An Extension-declared Resource is
bound to that declaring Extension; another Extension cannot claim or shadow it merely by knowing the
stable `ResourceId` and schema. Entity and Resource-scope owners are consumers, not provider
authorities. A service intentionally supplied by multiple independent Extensions is an
ExtensionPoint, not a wildcard Resource authority. Provision, restore, and migration validate the
exact authority, origin, declaration, scope, type, and duplicates before ownership transfers;
rejection returns the original value and reason.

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

The capture authority is runtime-private, move-only, and single-use under ADRs 0336 and 0337. It may
emit a durable `ResourceSnapshot`: cloneable or serializable code-free data that grants no authority
to close an owner, migrate a live slot, or install the same target twice. Restore revalidates the
exact declaration-bound provider, target scope/generation, schema, transaction disposition, and
duplicate-target state before publication. The separate `SealedResourceMigrationBatch` is the
move-only, transaction-bound, single-consumption authority for destructive in-process migration;
per-slot serialization and cloned snapshot bytes are not a safe point or patch transaction.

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

### Official docking panel descriptors

`fret-docking` owns the permanent `extension-contract` profile and its `extension::PANELS`
declaration: stable ID `667265742e646f636b696e670000000001`, diagnostic name
`fret.docking.panels`, schema 1, App scope, Multiple cardinality and the ordering defined above.
The host declares the point once through its existing Extension builder; providers contribute
`PanelDescriptor { title: String }` using their own local keys and a dependency on that host.
Panel identity is the exact `(ExtensionId, LocalContributionKey)` supplied by the runtime.
Titles may repeat and create no global panel-ID coordination requirement.

The schema rejects unknown fields and carries no UI element, callback, factory, decoder or lease.
Views synchronously lower observations through the same placement-scoped operation described
below; the owner crate adds no raw decoded-value accessor or parallel registry. U21 owns content,
placement and final docking runtime. Neither this metadata contract nor the temporary legacy
runtime certifies package-root admission or the U24a Extension journey.

### Third-party authoring boundary and managed sessions

The twelve ordinary nouns remain at the `fret` root. Their supporting author APIs live only in
focused `fret::resource` and `fret::extension` modules; there is no Extension prelude, mutable
Application escape, or second installer doctrine. One `Extension::builder(...)` family is the
ordinary entry to manifest construction, inert declarations, and final staging. Raw scope IDs,
owners, epochs, registrars, ledgers, tickets, dispatchers, and activation registries remain owner-
crate integration machinery.

Contribution identity is local to its provider Extension. The stable graph identity is
`(ExtensionId, LocalContributionKey)`, so independent Extensions never coordinate one global
contribution namespace. Duplicate local keys within one Extension fail staging. `ResourceId` is
stable across allowed scope instances and provider generations under its one declared provider
authority; it is not a multi-provider rendezvous identity. `ExtensionPointId` is the globally stable
contract identity used when consumers intentionally resolve contributions across providers.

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
callback remain in one exact owner/epoch-counted route. A decoder or callback panic records the exact
`(ExtensionId, LocalContributionKey, SubscriptionId)` target and distinct bounded phase before the
original panic resumes. Diagnostics retain neither payload bytes nor author panic text, and the
failed route plus active execution remain census blockers for mode-neutral recovery.

Explicit Task or Subscription cancellation always reaches the underlying operation. Dropping an
ordinary handle also requests cancellation, while a handle returned during Extension activation is
an observation of work retained by the exact root session. Dropping that observation does not detach
or cancel session-owned work. Natural completion may release the session retention without rewriting
the completed outcome as cancellation. Once completion wins the driver-exit race, later session
close cannot rewrite it as cancellation. The driver still owes exact acknowledgement by the
session-close deadline; a late acknowledgement preserves the completed outcome but produces a
quiescence timeout instead of a clean proof. An executor-side driver exit without runtime-requested
cancellation is a structured recovery failure rather than silent completion. During activation, the
runtime captures the callback terminal instant and resolves its deadline disposition before
publishing a synchronous Task driver failure or panic, so those Task outcomes cannot replace
`ActivationDeadlineExceeded`. Replacement, uninstall, and scope close request exact cancellation
before destroying the owning session. Terminal runtime shutdown first detaches every session and its
admission index, then drains and cancels the complete Task and Subscription registries while their
accounting authority is still alive; no Extension admission can occur after that detach.

A managed root Handler declaration fixes its target to the Application root and its payload and
response protocol to unit. Its code-free category (`Event`, `Action`, or `Command`) is part of the
committed contribution descriptor and graph fingerprint; callback code and captures are not. The
runtime registers the callback only through the exact opening session while ordinary dispatch is
closed, and invocation resolves the current `(ExtensionId, LocalContributionKey)` binding at the
call boundary instead of returning a cacheable generational `HandlerId`. The ordinary facade
exposes neither raw Handler routes/IDs nor `HandlerCx`; the callback receives only
`ExtensionSessionCx`. A returned `ExtensionFailure` is owned author data and does not disable the
Handler or manufacture recovery. A callback panic records the exact Extension and local key before
the original panic resumes.

Views and stateless components observe ExtensionPoints through placement-scoped, framework-
controlled decode operations. Closure scope alone is not a lifetime proof: the operation must either
lower the decoded value synchronously into the current counted frame, project it into a sealed
code-free product, or atomically transfer the value and exact provider lease into an owner-attributed
carrier. The ordinary facade cannot return a raw decoded `T` or an owning
`DecodedExtensionPoint<T>` without such a carrier. Deliberately leaking or cloning through ambient
side effects violates the same Extension contract as staging-time process side effects and is never
accepted as safe-point evidence.

Every owner-crate decode entrypoint uses the same hardened boundary. It validates the exact scope,
provider generation, and provider-local contribution before acquiring one active execution lease;
the decoded value is validated again before it may escape that boundary. A custom deserializer
panic records an exact `(ExtensionId, LocalContributionKey)` recovery reason, poisons that provider,
and resumes the original payload only after the execution lease is released. A normal malformed
payload remains structured author data and does not start recovery. If a decoded value becomes
unpublishable or its owning wrapper is dropped, destructor panic is isolated before the exact
provider lease is released and cannot become a second unwind.

Placement observation uses the same exact resolution chain as Resources. A Window checks its own
scope, then its currently attached Workspace when present, then App; a detached Window skips the
Workspace; Workspace checks itself then App; App checks only itself. Disallowed scope kinds are
skipped. A multi-provider point concatenates visible entries from nearer to farther scopes while
preserving the point's deterministic provider/priority/local-key order inside each scope. An
exclusive point selects the visible provider from the first scope in that chain that has one.

The observed contribution stamp includes provider origin/generation, local key, payload/schema
revision or stable digest, deterministic order, exact Scope generation, and resolution stamp.
Install, replacement, uninstall, payload change, order change, and scope change invalidate only
placements whose visible stamp changed. A known point with no visible providers is an observed empty
set and invalidates when a provider appears; an unknown or schema-conflicting point is a structured
author error, not an empty set. Synchronous lowering destroys decoded values while their exact
provider lease is still active; destructor panic is isolated, poisons the attributed owner, and
enters supervised recovery instead of becoming a second panic during frame unwind.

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
coordinator when eligible or U10a's mode-neutral recovery path; a new Extension owner generation alone is not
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

The ordinary facade projects this contract through a focused, borrowed
`fret::extension::Controller<'_>` issued only by the single Application lifecycle. Fresh install is
synchronous. Replace and uninstall may return a move-only `Operation` containing only the exact
lifecycle-issued identity plus code-free operation and Extension summaries. `Controller::poll`
consumes that handle and either returns a new move-only handle carrying the same transaction
identity or one terminal disposition. A foreign, stale, or already-consumed identity cannot poll
the lifecycle's current operation and is returned intact as `InvalidOperation`. Start outcomes
expose only their operation-specific reversible rejection, code-free commit, normal pending, or
`RecoveryRequired`; poll adds the non-mutating `InvalidOperation` disposition. None exposes the
deadline, wake hints, raw transaction, owner, Window identity, or restart reason. Dropping or
forgetting an `Operation` gives up author observation but never cancels ledger state. The runtime
deadline driver and consuming final exit may still settle that same transaction; a subsequently
presented old identity is stale rather than authority over another operation. When exact cleanup
authenticates an uncommitted incoming Extension, the author may take that value without consuming
the separate code-free recovery notification that still belongs to the application supervisor.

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

External Window UI products follow a two-mode departure contract. A fresh install, UI-free
transaction, or complete disjoint transaction may use the ordinary in-process path. A V1
replacement, uninstall, or cascade that intersects retained Window UI keeps the old graph and owners
open and returns runtime `ExtensionError::RestartRequired` before any departing owner enters
`Closing`; U8a's public lifecycle maps that disposition to `RecoveryRequired`. An incomplete or
unattributed product is always a conservative restart blocker; a global count is admission evidence,
not proof that any particular Extension owner reached zero.

ADR 0337 owns the later conditional all-Window coordinator that may enable an intersecting
in-process departure. It must reuse ADR 0344's publication/retirement authority and satisfy the full
interaction, presentation, liveness, and failure contract. The private substrate below constrains
that optional coordinator; it is not a U9a/U8a dependency and its existence does not enable the V1
path.

If ADR 0337's conditional coordinator is enabled, exact attribution may admit one private,
move-only reconstruction transaction bound to the originating runtime, graph revision, departing
Extension generations, and complete managed-Window set. It must validate all affected, preserved,
and absent Windows before mutation; retire every affected product and receipt before owner close;
retain only code-free descriptors across close and graph apply; build fresh products and placements;
reserve every source and presentation obligation; and atomically publish, present, revalidate, and
commit the complete set before dispatch reopens. Opening Extension sessions and activation deadlines
begin only after that final commit.

Duplicate, foreign, partial, stale, abandoned, timed-out, cleanup-failed, interaction-ineligible, or
presentation-failed transactions remain fail-closed under the first precise recovery reason. Failure
before `Closing` preserves the installed generation. Failure after `Closing` never reports rollback
or resumes old user code. No raw retirement, reconstruction, acknowledgement, or finalization proof
is part of the public Extension authoring surface.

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
- Every contribution has deterministic composite ownership and removal.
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
| Extension close becomes unrecoverable. | Perform complete validation before close and use mode-neutral recovery after the destructive boundary. |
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
   panic, unauthorized Extension provision/shadowing, and poison behavior preserve runtime
   invariants. Restore and migration recheck the exact declaration-bound provider authority.
5. Durable cloneable/serializable `ResourceSnapshot` bytes reject old typed values, stale owners,
   schema drift, duplicate target installation, and post-decode origin changes. The destructive
   in-process `SealedResourceMigrationBatch` and its tokens are move-only, transaction-bound, and
   reject duplicate consumption or replay.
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
    session retention before registry/accounting teardown. A managed root Handler commits its
    Application/unit/category descriptor, activates only for the exact opening generation, resolves
    only the current provider-local binding, and records an exact panic disposition without exposing
    raw Handler authority through the ordinary facade.
13. View and Component ExtensionPoint observations invalidate on provider generation, local key,
    payload/schema revision, order, Scope generation, and resolution stamp. A known empty point is
    observable; an unknown point is an error. Decoded values either lower in a counted frame, project
    sealed code-free data, or move with their lease into an attributed carrier. Raw owner-crate
    entry decoding shares the same exact pre/post validation, deserializer-panic attribution,
    decoded-value destructor isolation, and provider-lease cleanup as placement observation.
14. `EachWorkspace` and `EachWindow` consume one factory activation slot and create one child session
    for every current and future matching scope generation. Current-scope activation failure enters
    recovery; future-scope failure rejects that scope before publication; scope and Extension close
    tear down exact instances without residue or double-drop.
15. Package-only third-party Extension evidence covers conflict, activation, replacement, and
    uninstall without a mutable Application or owner-crate escape hatch. Fresh, UI-free, and
    complete disjoint replacement/uninstall finish in-process. An intersecting retained-UI
    transaction returns runtime `RestartRequired` before `Closing`. If ADR 0337's conditional coordinator
    is later enabled, additional evidence must prove one sealed all-Window reconstruction and
    presentation outcome through that shared coordinator.
16. In-process replacement rejects same-version and downgrade transactions. A same-version source
    rebuild reaches only the code-epoch coordinator or mode-neutral recovery.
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
    The facade wait handle is move-only, identifies exactly one lifecycle-owned replace/uninstall
    transaction, and exposes no scheduler data. Polling consumes one handle; pending returns a new
    move-only handle with the same transaction identity, foreign or stale identities are
    non-mutating, and abandonment cannot cancel or replace the ledger transaction.
20. Extension Subscription decode errors retire normally with exact attribution. Decoder and
    callback panics record distinct bounded phases for the exact Extension, contribution, and
    Subscription, preserve the original panic and sticky restart reason, and keep both the route and
    active execution counted.
