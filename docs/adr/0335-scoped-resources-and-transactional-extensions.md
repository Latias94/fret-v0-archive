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

Last amended: 2026-07-18

Decision owner: scoped ambient/shared state, Resource observation and migration, Extension manifests,
ExtensionPoints, contribution ownership, and install/replace/uninstall visibility.

## Context

Fret currently has three global-extension stories:

- raw TypeId-indexed globals in the application container;
- app-owned Plugins whose registrar can reach mutable application state;
- ecosystem installers and bootstrap callbacks that mutate registries, services, and assets
  directly.

State is similarly split among Model handles, LocalState, raw globals, typed service registries,
and element-local storage. These paths do not express App/Workspace/Window lifetime, do not provide
one deterministic override rule, and cannot reliably attribute every handler, task, menu, panel,
or service to the extension that installed it.

That ambiguity is already costly for ordinary teardown and replacement. It is unsafe for structural
live-code rebuilds because a typed global, callback, future, or drop implementation can keep old
code reachable after the runtime believes an extension was removed.

vNext separates two concepts:

- `Entity<T>` is independently owned dynamic identity under ADR 0334.
- `Resource` is a stable key resolved through an explicit lifetime scope.

It also replaces Plugin/install hooks with an inert, attributable Extension contribution graph.

## Decision

### 1. Define three distinct generational Resource scopes

The runtime provides these scope kinds:

- **App**: process/runtime-wide services and shared state.
- **Workspace**: state shared by a connected set of windows and workspace-owned Entities.
- **Window**: state and services bound to one target window lifetime.

Every scope has a generational `ScopeId`, an owner, an open/closing/closed lifecycle, and explicit
parent/attachment edges.

Every Window scope also has a monotonic resolution stamp. Attach, detach, and reattach advance that
stamp even when a particular lookup would still resolve to the same slot. A render attempt captures
the stamp so a candidate built under an old Window/Workspace attachment cannot publish later.

A Window may attach to one Workspace, move to another Workspace, or detach while remaining alive.
Window lifetime and Workspace lifetime do not collapse into one another. The default resolution
chain is:

```text
Window -> attached Workspace, when present -> App
```

A detached Window resolves Window then App. A Workspace resolves Workspace then App. App resolves
only App.

Rebinding a Window invalidates only consumers whose resolved Resource slot changes. It does not
recreate unrelated Entities or mutate the Workspace lifetime.

Scope teardown is descendants-first and deterministic. Window descendants close before the
Window scope; Workspace-attached Windows and child scopes close or detach according to an explicit
teardown plan before Workspace Resources drop; App closes last.

Resource destruction is destructive even when `Drop` panics. Independent handlers and Resources
still receive one teardown attempt, the failed provider remains poisoned with an explicit carrier
ledger blocker, and no retry may certify epoch zero. A retry may finish structural scope cleanup;
that cleanup result does not clear the provider failure or turn the runtime healthy again.

### 2. Give every Resource stable identity and schema metadata

A Resource declaration has a stable, versioned identity independent of Rust type identity:

```text
ResourceId
schema name and version
allowed scope kinds
snapshot/migration policy
provider owner
slot revision
```

`ResourceId` names a scoped slot, not an independently reference-counted value. Multiple values of
the same Rust type require distinct stable Resource declarations or Entities; the type alone never
selects durable identity.

`TypeId` may be used as an active-epoch implementation index after a Resource declaration is
resolved. It cannot appear in snapshots, persistence, wire data, stable diagnostics correlation,
or cross-epoch matching.

Each installed slot records:

- its `ResourceId` and schema version;
- the exact `ScopeId` and scope generation;
- the owning Extension or runtime owner;
- a monotonically increasing revision;
- the current epoch-local typed value;
- its migration capability and code-carrier ledger entry under ADR 0336.

Only a Runtime or Extension owner may provide a Resource. Entity and Resource-scope owners are
lifetime consumers rather than provider authorities and are rejected before value ownership or
decode begins.

### 3. Separate required and optional lookup

Required Resource lookup returns a typed value or a structured missing/closed/schema error. It does
not silently synthesize a default.

Optional lookup returns absence when no eligible slot exists. Absence is itself an observed
resolution outcome so installing or removing the nearest eligible provider invalidates consumers
that previously observed absence.

Lookup records the resolved `(ResourceId, ScopeId, scope generation, slot revision)` against the
current View placement's render attempt. A nearer override invalidates only current placements whose
resolution changes; mutation of one slot invalidates only placements that published an observation
of that slot/revision.

Nested RenderOnce components record against the enclosing placement attempt as required by ADRs
0334 and 0344. Resource lookup never gives a stateless component a hidden identity.

### 4. Make Resource mutation one checked transaction

Resource mutation occurs through a scope-aware update capability. The runtime:

1. resolves and validates the exact slot and generation;
2. acquires one checked update lease;
3. runs the mutation without exposing the store internals;
4. restores all borrow/store invariants before propagating unwind;
5. commits the new revision only after a successful update;
6. coalesces and publishes one notification after the value is back in the store.

Same-slot reentrant mutation fails deterministically. Read-during-write, write-during-read, stale
scope, and closing-scope behavior is identical in debug and release; strict mode may add diagnostics
but cannot change correctness semantics.

Successful mutation advances the slot revision and computes placement invalidation only after the
value is restored to runtime ownership. No consumer can observe a leased-out or half-mutated value,
and there is no parallel manual-notification path. Stronger invalidation requirements win when
multiple dependency changes coalesce in one runtime turn.

Provider ownership transfers only after origin, scope, declaration, type, and duplicate-provider
validation succeeds. A rejected provision returns the original typed value to its caller together
with the structured reason; the runtime does not run unowned user `Drop` code or register a phantom
typed-state carrier for a value it never accepted.

### 5. Restrict cross-epoch Resource persistence to code-free data

An epoch-persistent Resource crosses a patch boundary only as:

- a sealed kernel-owned code-free value;
- versioned bytes produced before teardown; or
- a versioned code-free DTO with an explicit schema.

The snapshot contains `ResourceId`, source schema version, scope identity/attachment data where
allowed, and payload. It never contains a typed pointer, Rust layout, `TypeId`, vtable, function
pointer, future, closure, allocator ownership, or old-epoch drop implementation.

The old typed Resource value and all of its drop glue are destroyed before ADR 0337 permits patch
application. New-epoch code loads a descriptor, validates the schema, and reconstructs or migrates a
new typed value afterward. A migration cannot call back into old code or retain both typed values.

Restore validates the provider origin before decode and validates it again after decode before slot
publication. If the decode callback closes or invalidates that owner, the decoded value is destroyed
under the active execution lease and the restore fails without publishing a slot.

Resource snapshots are process-local live-code data. They are not a general persistence format or
a stable Rust ABI.

The U4 per-slot snapshot operation is a destructive mechanism primitive, not a patch transaction.
It does not prove a safe point or quiescence, batch multiple slots atomically, bind a teardown
transaction ID, or prevent replay. U10 must place it behind a runtime-private, single-use
coordinator capability and own batch visibility and failure semantics before ADR 0337 can consume
it.

### 6. Define an Extension as a manifest plus inert contributions

An Extension manifest declares:

- stable `ExtensionId` and semantic/schema version;
- runtime/framework compatibility constraints;
- required and optional Extension dependencies;
- declared Resource providers;
- contributions to typed `ExtensionPoint`s;
- every command, keymap, menu, panel, handler, registry entry, Task, and Subscription owner it may
  create;
- its uninstall/replacement and state-migration declarations.

The registrar is a staged-data builder. It may construct code-free descriptors and declare
owner/epoch-bound factory or handler capabilities, but its API grants no capability to:

- access mutable live application state;
- escape an `&mut App` or raw runtime store;
- resolve or mutate live Resources;
- spawn work or create a Subscription;
- access a host, renderer, runtime registry, task executor, or subscription source;
- publish callbacks or other side effects before commit.

This is a capability boundary, not a sandbox. Trusted Rust staging code can independently call
ambient process APIs such as the filesystem, environment, or a networking library; doing so during
staging violates the Extension contract. Framework-supplied staging APIs remain inert and
discardable, and external work begins only through post-commit owner-bound activation.

### 7. Make ExtensionPoints typed and deterministic

An `ExtensionPoint<T>` has a stable ID, schema/version, allowed scopes, contribution cardinality,
ordering policy, and owner rules.

Cardinality is explicit:

- **exclusive**: exactly zero or one active provider; any staged conflict rejects the whole graph;
- **multi-provider**: providers are ordered by a deterministic total order declared by the point,
  such as dependency topology followed by manifest priority and stable Extension ID.

Insertion order, HashMap iteration, filesystem discovery order, and thread scheduling cannot affect
the visible contribution order.

The live contribution snapshot contains code-free descriptors and stable generational IDs. Any
factory or callback code resides in the owner/epoch registry defined by ADR 0336.

### 8. Stage and validate the complete graph before visibility

Installation and replacement first create a complete staged graph. Validation checks at least:

- manifest/schema compatibility;
- dependency existence, versions, and cycle freedom;
- Resource identity, scope, schema, and ownership conflicts;
- ExtensionPoint cardinality and contribution order;
- command/keymap/menu/panel identity conflicts;
- declared owner coverage for every code or work carrier;
- migration descriptor availability;
- capability and target restrictions;
- an infallible, code-free live-snapshot representation.

Any validation failure discards the entire staged graph. It changes no live Resource, registry,
handler, menu, panel, task, subscription, or revision.

### 9. Name the activation and destructive boundaries

For a fresh install with no departing owner, a validated contribution snapshot can be swapped into
the live graph atomically and the new owner opened.

Replacement and uninstall use this order:

```text
stage replacement/uninstall plan
-> validate complete future graph while old owner remains active
-> reach runtime safe point
-> close departing owner entry gates
-> cancel owner-bound Tasks and Subscriptions
-> detach/unregister external sources and drain callback leases
-> destroy futures, unregister closures, and driver carriers
-> acknowledge terminal exits and issue QuiescenceProof
-> snapshot allowed Resource data
-> reverse-topology drop old code and typed values
-> prove owner census zero
-> infallible contribution snapshot swap
-> open new owner, if any
-> start post-commit activation work
```

External unregister and callback drain are part of Subscription quiescence. They cannot be moved
after `QuiescenceProof` or treated as best-effort cleanup. The live registry snapshot is not mutated
before close/quiescence/drop succeeds. The old Extension remains fully active through stage and
validation.

Closing the old owner is destructive: cancelled work and external unregistration cannot honestly be
rolled back. Therefore:

- failure before closing discards staging and leaves the old version intact;
- quiescence timeout, drop panic, unregister uncertainty, nonzero census, or any other failure after
  closing requests controlled restart;
- the contribution snapshot swap is prevalidated and infallible;
- no path claims that the old Extension was restored after destructive close.

ADR 0336 owns the safe-point, quiescence, teardown, and census capabilities. This ADR owns when an
Extension transaction may consume them and what becomes visible.

### 10. Start fallible or external activation only after commit

Opening an owner may schedule owner-bound Tasks and Subscriptions after the contribution snapshot is
visible. External I/O, watchers, registrations, and other fallible work begin only through those
owned lifecycles.

Such activation is not part of the rollback-capable staging transaction. A failure follows the
declared Task/Extension health policy and may initiate an explicit uninstall or restart, but it does
not pretend external side effects were rolled back. Replacement activation failure after the old
owner has closed is restart-required.

### 11. Attribute every contribution and remove in reverse dependency order

Every active Resource, handler, Task, Subscription, command, keymap, menu, panel, factory, and
registry entry identifies its Extension owner and epoch.

Removing an Extension with active dependents fails and names those dependents unless the caller
requests an explicit cascade. Cascade close order is reverse dependency topology; installation/open
order is forward topology. Within one topology level, stable Extension ID supplies deterministic
order.

Successful uninstall leaves no owner contribution, code carrier, work item, Resource slot, or
registry revision residue. Its contribution fingerprint matches the graph that would have existed
had the Extension never been installed, except for explicitly monotonic diagnostics/audit records.

### 12. Keep panel and command integration code-free at the graph boundary

Panel, menu, command, keymap, and similar contributions use stable data descriptors. A descriptor
may refer to a generational handler/factory ID owned by the Extension, but it does not retain a Rust
closure or trait object.

This permits official docking panels and third-party panels to install through the same public
Extension transaction without giving the host or registry mutable application access.

## Entity versus Resource

Use `Entity<T>` when the value:

- has independently owned dynamic identity;
- needs strong/weak handles or last-owner release;
- represents a document, editor model, stateful child View, or other object whose lifetime is not
  identical to a scope slot.

Use a Resource when the value:

- is ambient/shared environment or a service resolved from App/Workspace/Window scope;
- is intentionally replaced or shadowed by scope;
- must be provided by an Extension;
- carries explicitly migratable process-local state across a code epoch.

Do not create multiple same-type Resource instances as a substitute for Entities, and do not pass
ad hoc Entity handles everywhere as a substitute for scoped environment.

## Supersession and Amendment

This ADR supersedes the old Plugin/installer, Model/global observation, app-owned integration, and
state-lane portions listed in metadata. ADRs 0334, 0336, and 0338 carry their identity, work, and
topology aspects.

ADR 0344 amends Resource observation and Window visibility: dependency products belong to placement
attempts, Window attachment is guarded by a resolution stamp, and the dependency segment becomes
active with the same `WindowPublicationId` as the tree and handlers.

It amends:

- ADR 0013: DockGraph and stable panel data remain code-free; panel contributions become
  Extension-owned and Workspace/Window scope is separate from an OS Window object.
- ADR 0065: icon definitions and stable IDs remain; pack installation becomes a deterministic
  Extension contribution rather than manual global mutation.
- ADR 0112: UI asset caches become scoped Resources installed by Extensions while renderer handles
  remain code-free IDs.
- ADR 0326: query clients/caches are optional scoped Resources, per-run mutation state remains
  Entity/recipe-owned, and actual work uses ADR 0336 Tasks/Subscriptions.

## Consequences

### Positive

- Scope, override, observation, teardown, and migration are explicit and testable.
- Extension install failure cannot leave a half-visible registry.
- Replacement does not make an impossible rollback claim after cancellation begins.
- Every global contribution has an owner and deterministic removal path.
- Third-party Extensions use the same public boundary as official defaults.
- Resource migration can support structural live-code rebuild without retaining old Rust values.

### Costs

- Existing globals, Plugin registrars, bootstrap installers, and service registries require a full
  migration.
- Extension descriptors and Resource schemas need stable identities and version governance.
- Owner quiescence can turn a local replacement failure into a process restart.
- External activation must be redesigned as owned work instead of imperative setup callbacks.

## Rejected Alternatives

- **Rename Plugin to Extension but keep `app_mut()`:** preserves the unbounded mutation and partial
  install problem.
- **Use TypeId as Resource identity:** cannot support stable scope observation, snapshots, or epoch
  migration.
- **Make Resources reference-counted Models:** collapses scoped ambient state and dynamic identity
  back into one ambiguous doctrine.
- **Swap the live graph before old-owner quiescence:** can expose two active external sources and
  leaves no honest recovery after timeout.
- **Quiesce after commit and roll back on failure:** cancellation and unregistration are not
  reversible.
- **Expose spawn or external-I/O capabilities through the registrar:** makes validation observable
  and destroys atomicity. Ambient process I/O remains a trusted-caller contract because Rust cannot
  sandbox arbitrary staging code.
- **Keep installer functions as a second public path:** prevents complete contribution attribution
  and uninstall/replacement guarantees.

## Required Evidence and Gates

The contract is `Partially aligned`. U4 implements the Resource half, U5 implements the synchronous
transactional Extension slice, and U6 integrates owner-bound asynchronous close into those
transactions in `fret-runtime`:

- `crates/fret-runtime/src/resource/` owns stable declarations, generational App/Workspace/Window
  scopes, nearest lookup, exact weak slots, checked update and dependency state, code-free snapshot
  envelopes, and schema migration routes;
- `crates/fret-runtime/src/resource/{application,dependency,observe}.rs` records exact Resource
  observations. Legacy consumers still use the Entity-keyed lane, while U8 View attempts publish
  placement/publication consumers filtered through the current Window head;
- `crates/fret-runtime/src/window_publication.rs` binds platform Window IDs to generational Window
  scopes and owns the first production placement/publication dependency segment;
- `crates/fret-runtime/src/application.rs` integrates Resource carriers with owner/epoch fencing,
  descendants-first handler/Resource teardown, panic continuation, and Application shutdown;
- `crates/fret-runtime/tests/{resource_scopes,resource_observation,resource_epoch_migration}.rs`
  cover scope attachment and ABA, absence/shadowing/revision semantics, rejected-value ownership,
  stale transactions, exact-slot dependency fan-out, post-decode origin revalidation, panic
  restoration, provider poison, snapshots, schema failure, and typed reconstruction across a
  simulated epoch boundary;
- `crates/fret-runtime/src/extension/` owns inert manifests and registrars, stable contribution
  identities, typed ExtensionPoints, deterministic dependency/override resolution, owner-attributed
  Resource/command/keymap/menu contributions, single-use handler activation, and staged
  install/replace/uninstall/cascade transactions;
- `crates/fret-runtime/src/application.rs` adds a runtime entry gate, a global pre-close
  `ActiveExecution`/`FrameLocal` preflight, owner TaskGroups, non-blocking quiescence polling,
  asynchronous Extension close/resume, and sticky restart evidence for failures after the
  destructive boundary;
- `crates/fret-runtime/src/{task.rs,subscription.rs,task_group.rs}` and
  `crates/fret-runtime/src/extension/{activation,ledger,transaction}.rs` bind activated work to its
  Extension owner, close Task/Subscription gates, run unregister drivers, drain callback leases,
  reap capability bindings only after terminal acknowledgement, and require `QuiescenceProof`
  before departing state is torn down;
- `crates/fret-runtime/tests/{extension_transactions,extension_replacement,extension_dependency_teardown,runtime_restart_gate}.rs`
  cover invisible rejection, dependency and identity conflicts, deterministic ordering, retained
  point-entry fencing, replacement/uninstall/cascade visibility, capability ownership, teardown
  panic, activation failure, and restart-gate behavior.
- U7 adds stable App-scoped declarations for Keymap, I18n, and the temporary pre-U21 docking
  settings bridge in `crates/fret-runtime/src/ui_resources.rs`, plus the effective application
  settings declaration in `crates/fret-app/src/settings.rs::SETTINGS`. Concrete application defaults
  and config producers use checked Resource provision/update in
  `crates/fret-app/src/{defaults.rs,keymap.rs,settings.rs,core_commands.rs}`, shortcut routing consumes Keymap through
  `crates/fret-ui/src/tree/shortcuts.rs`; the legacy desktop and web runner change-propagation
  modules drain committed Resource changes until the host cutover.

U5 completes complete-graph validation and synchronous contribution visibility. U6 adds the
portable Task/Subscription `QuiescenceProof`, including external unregister and callback drain, but
does not claim ADR 0336's stronger `LiveCodeSafePoint` or `OldEpochZeroProof`. The current preflight
still rejects live execution before closing rather than proving every frame/dispatch/host category
is settled. Typed Resource materialization is guarded after close and forces restart if it panics;
it is not yet the allocation-free multi-slot patch transaction owned by U10.

Full alignment still requires:

- migration of every UI Resource consumer to the placement/publication lane and deletion of the
  parallel Entity-keyed compatibility path;
- the complete ADR 0344 Window product transaction, including handler, semantics, cache,
  virtualization, Query-observer, and interaction-state membership rather than Resource
  dependencies alone;
- U10 runtime-private `LiveCodeSafePoint`, single-use teardown capability, allocation-free
  multi-Resource snapshot/swap, restore replay defense, and real patch-epoch coordination;
- whole-family conversion of remaining legacy `fret_app::App` applications and custom test hosts
  to `Application`; no raw-Global compatibility bridge is accepted for those families;
- panel, target-host external-registration contribution integration, target-runner join evidence,
  and zero-residue diagnostics for every contribution category;
- an independently packaged third-party Extension that contributes a Resource, command, menu,
  custom ExtensionPoint, and official panel descriptor through public APIs only.

U6 now owns portable Task/Subscription quiescence. U10 owns the stronger safe-point/teardown
capability, multi-Resource snapshot transaction, restore replay defense, and real patch-epoch
coordination. Until U10 lands, the U4 snapshot API and U5/U6 close path are not evidence of an
atomic live-code patch.

## Reference Evidence

- Current application globals and models: `crates/fret-app/src/app.rs`
- Removed Plugin compatibility surface and the single transactional Extension path:
  `crates/fret-app/src/lib.rs`, `crates/fret-runtime/src/extension/`
- Current runtime model lifecycle: `crates/fret-runtime/src/model/`
- Current ecosystem installers: `ecosystem/fret/src/`, `ecosystem/fret-bootstrap/src/`
- Current docking contribution surfaces: `ecosystem/fret-docking/src/`
