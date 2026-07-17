# ADR 0339: Query Resource Ownership and Cache Lifecycles

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "not-implemented",
  "vnext_contract_domains": [
    "query-resource-lifecycle"
  ],
  "supersedes": [
    "0225"
  ],
  "amends": [],
  "amended_by": [
    "0344"
  ]
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Not implemented

Date: 2026-07-14

Decision owner: scoped Query service ownership, stable query identity, observer attachment, cache
entry lifetime, fetch Task ownership, completion admission, freshness, invalidation, and garbage
collection.

## Context

The pre-vNext `fret-query` implementation proved useful behavior: typed keys, stale-result rejection,
inflight deduplication, explicit invalidation, retry policy, and cache retention. Its ownership model
is nevertheless tied to the architecture being removed:

- `QueryClient` is reached through an application global rather than a scoped Resource;
- each result is stored in a pre-vNext model-backed query state;
- `use_query*` calls infer observer attachment from consecutive `FrameId` values;
- raw futures enter a legacy executor and completions arrive through an unoriginated inbox;
- cache entries, observers, inflight work, and garbage collection do not have independent owners;
- a frame that skips a builder because of subtree reuse can look like an unmount;
- cancellation rejects stale values but cannot prove that old future/drop code has quiesced.

That design cannot become safe for Extension replacement or live code by adding an epoch field to
the inbox. It also makes a render call secretly manage network liveness, which is difficult to
explain and impossible for a stateless `RenderOnce` component to own honestly.

TanStack Query is a useful behavioral reference for separating freshness, observer activity,
inflight work, cached data, and garbage collection. Fret adopts those outcomes, not its React hook
surface, JavaScript global-client conventions, or web-only focus/network assumptions. GPUI's
explicit Entity and Subscription ownership is the closer Rust lifetime model.

This ADR defines the final U21 contract. The U6 legacy Query/Mutation adaptations are migration
evidence only and do not partially implement this ADR.

## Decision

### 1. Make Query an ecosystem service rooted in a scoped Resource

`fret-query` remains one focused ecosystem crate. It contains a pure cache-policy module and a thin
`fret-runtime` adapter; this contract does not create separate cache, observer, core, or UI crates.
A later split requires an independently useful dependency boundary and measured build or reuse
benefit.

One `Resource<QueryClient>` is resolved through the normal App, Workspace, or Window Resource
scope. Its cache storage is implementation-private and owned by that exact Resource slot. There is
no process-global client, `Arc<dyn QueryClient>` service locator, thread-local default, or second
client hidden in an authoring facade.

Scope defines lifetime and sharing:

- App scope shares entries across all attached workspaces and windows;
- Workspace scope shares entries only across that workspace's windows;
- Window scope isolates entries and closes them with the target window.

Nearest Resource resolution and shadowing follow ADR 0335. Each placement-owned Query binding
remembers the resolved Resource slot generation. Window reattachment invalidates the placement's
captured scope stamp; the next complete Window publication atomically retires the old observer and
activates a binding resolved in the new environment. No Entity-owned observer silently changes
caches behind another placement.

### 2. Use stable definitions and code-free structural keys

`QueryDefinition<K, V, E>` declares one typed query family. It contains stable, code-free metadata:

- a globally unique semantic `QueryDefinitionId`;
- key and value schema versions;
- a deterministic key encoder and diagnostic redaction policy identified through registered code;
- default freshness, retry, refetch, and garbage-collection policy;
- an optional code-free snapshot schema for data explicitly allowed to cross an epoch.

The definition value itself does not retain a fetch closure. A `QuerySource` contribution binds the
definition to a fetch factory in an owner/epoch code registry during post-commit Extension
activation. Staging contains only the inert descriptor. Two live sources for one definition and
scope are a validation conflict unless an explicit Extension override relationship selects one.

`QueryKey` is the definition ID plus canonical code-free key bytes and their digest. Equality checks
the canonical bytes, not only a hash. Rust `TypeId`, debug strings, pointer identity, arbitrary
`Hash` output, and frame-local element identity are not stable query identity. Sensitive key fields
may be redacted in diagnostics without weakening exact in-memory equality.

### 3. Represent dynamic cache entries as Entities

Each resolved key maps to one generational `Entity<QueryEntry<V, E>>`. Resource scope owns the cache
index; the Entity owns dynamic state and revision identity. Each placement that renders the entry
records a normal Entity dependency through its render attempt. The erased heterogeneous index is
runtime-owned typed state and remains an epoch carrier. It is never classified as code-free merely
because it is behind `Any` or `Arc`.

The cache index stores a weak generational entry reference plus policy/deadline metadata. Strong
ownership exists only while at least one of these reasons applies:

- an observer is attached;
- an owner-bound fetch or retry is active;
- an explicit prefetch/pin lease is active;
- unobserved cached data is inside its retention deadline;
- a controlled snapshot/teardown transaction temporarily owns the entry.

Entry generation and fetch generation are distinct. Reusing an index slot cannot make a late result
valid for a new entry, and starting a newer fetch cannot make an older completion current.

### 4. Make observer attachment declarative and placement-owned

`ViewCx::query` declares a stable Query binding in the current `WindowBuildDraft`. Its identity is
the current `RenderConsumerId` plus the structural Query key; an explicit stable binding coordinate
is required only when one placement intentionally needs multiple observer policies for the same
key. The binding resolves `QueryClient` through that placement's Window scope, attaches to one
entry, and evaluates attach-time fetch policy exactly once when the Window publication activates it.

The runtime's RAII `QueryObserver` controls cache/fetch liveness; it is private publication
machinery, not a field stored in the View Entity and not a render invalidation subscriber. Rendering
reads the Query-entry Entity through the current placement attempt. A successful entry update
therefore invalidates every current placement that read it through the normal Entity dependency
graph.

Observer liveness never depends on render frequency, consecutive frame IDs, subtree traversal, or a
periodic hook call. Valid cache reuse copies the binding coordinate into the next candidate
publication. Changing a key or Window Resource environment stages a new observer and retires the old
one atomically with the Window head. Detaching one placement cannot detach another placement's
observer, even when both render the same Entity/View state.

A stateless `RenderOnce` component cannot declare, retain, rekey, or detach a Query observer because
`ComponentCx` has no lifetime of its own. It receives a `QuerySnapshot` or domain-specific data as a
property. Long-lived background cache retention uses an explicit prefetch/pin lease rather than a
hidden UI observer.

### 5. Separate data status from fetch status

`QuerySnapshot<V, E>` is an immutable read model. It exposes orthogonal state rather than one enum
that discards useful combinations:

- optional last accepted data and its update timestamp;
- optional last accepted error and its timestamp;
- `QueryDataStatus`: pending, success, or error;
- `QueryFetchStatus`: idle, fetching, or paused;
- freshness and invalidation state;
- current fetch generation and failure count for diagnostics;
- whether the snapshot is placeholder/initial data when those policies are used.

A background refetch keeps accepted data visible while `fetch_status == Fetching`. Cancellation does
not erase accepted data. A failed refetch may expose both previous data and the latest error. Empty
domain data is successful data, not an engine-level pending state.

Snapshot values may use runtime-owned shared storage for cheap reads, but their typed value, error,
allocator, and drop glue remain attributed carriers. Public snapshots contain no callbacks,
executor handles, mutable cache access, or hidden observer lease.

### 6. Bind every fetch, retry, and completion to runtime ownership

Starting a fetch creates an ADR 0336 owner-bound `Task` under the Query entry owner and source
Extension epoch. `fret-query` submits only opaque `SendDriver` or `LocalDriver` values through the
managed executor surface. It cannot import `LegacyFutureSpawner`, construct a managed driver, or
send a raw future through a side channel.

Every result envelope carries:

- `CodeOrigin` for the source owner and epoch;
- Query Resource slot generation;
- Query entry identity and generation;
- fetch generation;
- a typed success or error payload.

Runtime ingress validates origin and scope before typed Query dispatch. Query admission then checks
entry and fetch generation. A rejected completion is destroyed on the runtime thread under census
accounting and cannot mutate state or publish placement invalidation.

Data delivery and terminal control are separate. A bounded result queue may apply declared
backpressure, but task exit, cancellation acknowledgement, driver destruction, and Query inflight
release cannot be evicted with data. The terminal state is committed before the runtime notifier is
called. Cache eviction and owner quiescence read durable terminal state rather than inferring exit
from an absent result.

An observer does not own the shared fetch. The Query entry owns it, so removing one of several
observers cannot cancel work needed by the others. When the last observer detaches, policy may keep
the fetch for cache fill or request cancellation; either path remains entry-owned and must
acknowledge before entry teardown.

### 7. Keep freshness and refetch triggers independent

`stale_time` answers only whether accepted data is fresh. Time becoming stale never starts work by
itself.

A fetch may start only from a named trigger:

1. first observer attach when no accepted data exists;
2. observer attach when data is stale and attach-refetch policy permits it;
3. explicit `refetch`;
4. explicit key or namespace invalidation when active-refetch policy permits it;
5. an explicit retry policy after a classified failure;
6. an opt-in focus, reconnect, or interval Subscription installed by a target integration.

Focus and connectivity are capabilities supplied by the active target host, not universal booleans
inside `fret-query`. Interval refetch is an owner-bound Subscription, not a frame counter. Defaults
perform no hidden polling and no retry unless the declared default policy says otherwise.

One entry serializes fetch admission. The default deduplicates concurrent requests. Explicit
replace mode requests cancellation of the prior Task and starts the successor only according to the
declared overlap policy. Parallel mode, if retained, records every generation and applies only the
declared winner; it never relies on completion order accidentally.

### 8. Give cache entry, observer, inflight, and GC independent lifecycles

The lifecycle is:

```mermaid
flowchart TD
    S[Scoped Resource QueryClient] --> I[Weak generational cache index]
    I --> E[Entity QueryEntry]
    P[Current View placement publication] -->|declarative binding| O[QueryObserver]
    O -->|strong observation lease| E
    E -->|start with source origin| T[Owner-bound Task]
    T -->|origin + scope + entry + fetch generation| C[Runtime completion admission]
    C -->|accepted| E
    C -->|stale or closed| D[Accounted payload destruction]
    E -->|revision invalidates published readers| P
    O -->|detach| G{observer / inflight / pin?}
    T -->|terminal acknowledgement| G
    G -->|yes| E
    G -->|no, retention deadline pending| R[Unobserved retained data]
    R -->|reattach| E
    R -->|deadline| X[Evict index and release Entity]
    X --> Q[Cancel if required, await quiescence, then drop]
```

The cache uses monotonic deadlines and a scheduled maintenance wake or deadline heap. It does not
scan every entry on every UI frame. Garbage collection can release an entry only when:

- observer count, prefetch count, and pin count are zero;
- no accepted driver or unregister operation is unacknowledged;
- the retention deadline has elapsed;
- no snapshot/teardown lease is active;
- index generation still names the same entry.

If policy requires cancellation at eviction, eviction first closes fetch entry, cancels work, and
awaits quiescence. The index is not reused and typed state is not dropped before acknowledgement.
A timeout follows runtime restart policy; it is not converted into successful GC.

### 9. Integrate Query sources with Extension and live-code teardown

The QueryClient Resource, each Query source registry entry, cache entry, observer, Task,
Subscription, result envelope, and snapshot lease has an attributable owner and epoch.

Replacing or uninstalling a source Extension performs this order:

```text
close source and query-entry admission
-> detach target-host refetch Subscriptions
-> cancel source-owned fetch/retry Tasks
-> drain callbacks and acknowledge drivers
-> issue QuiescenceProof
-> snapshot only explicitly declared code-free query data
-> drop typed snapshots, errors, entries, and source registry code
-> prove census zero
-> activate the replacement source
-> restore only schema-compatible code-free data
```

Cached `V` or `E` values do not cross an epoch by default. An opted-in snapshot codec runs only
under ADR 0335/0336 teardown restrictions and emits sealed, versioned code-free bytes. Restore
validates definition ID, key schema, value schema, scope attachment, and target epoch before typed
decode. A cache hit is never evidence that an old typed value is safe to reuse after patch apply.

### 10. Keep Query and Mutation as distinct owners

Query represents idempotent reads, observation, cache identity, freshness, and refetch. Mutation
represents an explicit submit attempt and its caller-visible completion history. A Mutation may
invalidate exact Query keys or namespaces after a committed success, but it does not masquerade as
a zero-cache-time Query and Query does not absorb submit retry semantics.

Mutation migration must use the same owner-bound Task and origin admission rules, but it retains its
own entity/attempt lifecycle. This ADR supersedes only the Query lifecycle contract; it does not
freeze a combined Query/Mutation mega-client.

### 11. Freeze a small public Query vocabulary

The intended public nouns are:

- `QueryClient`: scope-resolved service Resource value;
- `QueryDefinition<K, V, E>` and `QueryKey<K, V, E>`: stable family and structural identity;
- `QuerySnapshot<V, E>`: immutable render input;
- `QueryOptions`, `QueryPolicy`, and focused policy enums;
- `QuerySource`: Extension-owned fetch registration.

The cache map, erased entry, inbox/control lanes, fetch record, deadline heap, registry IDs, and
driver adapters remain private. `QueryCache`, `QueryEntry`, `QueryRuntime`, and executor handles are
not parallel public control planes.

The ordinary flow is intentionally explicit:

```rust,ignore
static TODOS: QueryDefinition<TodoFilter, Vec<Todo>, ApiError> =
    QueryDefinition::new("app.todos", 1);

struct TodosView {
    filter: TodoFilter,
}

impl View for TodosView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<Self> {
        let todos = cx.query(&TODOS, &self.filter, QueryOptions::default());
        TodosPanel::new(todos)
    }
}
```

The exact convenience method placement may be refined during U21 consumer testing, but the example
cannot be replaced by a FrameId hook, Entity-owned Window observer, hidden global, raw executor, or
stateless-component-owned observer. `cx.query` stages a code-free binding coordinate and reads the
entry through the existing placement attempt; it does not retain render code.

## Relationship to ADR 0344

ADR 0344 amends observer ownership and visibility. Query-entry Entity state remains owned by the
resolved QueryClient cache, while UI observer reachability belongs to a mounted placement and one
`WindowPublicationId`. The Window head activates the Query binding with tree, handler, membership,
and dependency products; Entity revision invalidation remains the sole render-subscriber path.

## Consequences

### Positive

- Observer lifetime follows current placement publication reachability rather than render cadence.
- Query cache reuse remains independent from one component's mount/unmount behavior.
- Entity revision dependencies invalidate only current placements that rendered the changed entry.
- Fetch Tasks, external refetch sources, and late completions participate in the same quiescence
  proof as the rest of vNext.
- App, Workspace, and Window caches become ordinary scoped configuration rather than special-case
  globals.
- The API retains TanStack-like freshness and cache behavior without importing React hook semantics.

### Costs

- Window publication preparation must reconcile placement-owned Query bindings and inactive
  observers together with tree/dependency products.
- Query sources need stable definition IDs, schemas, and attributable Extension activation.
- Heterogeneous typed cache storage requires strict census and teardown accounting.
- Target focus/connectivity refetch requires explicit host integration.
- Live-code data retention requires a deliberate codec; arbitrary typed cache values are discarded.

## Alternatives Rejected

- **Keep frame-based `use_query` and add epochs:** frame gaps still conflate rendering with observer
  lifetime, while an epoch field rejects values without proving the future and drop path exited.
- **Copy TanStack Query's hook and global-client API:** preserves web framework assumptions that do
  not match Entity/View ownership, stateless RenderOnce components, scoped Resources, or native
  multi-window lifetimes.
- **Store one Resource per Query entry:** dynamic identity, weak indexing, and last-strong-release
  are Entity responsibilities. Thousands of ambient Resource slots would blur ADR 0334/0335 and
  make scope revision fan-out coarse.
- **Make each observer own its fetch Task:** duplicate observers would duplicate work, and dropping
  one observer could cancel a shared request still needed by another.
- **Let the cache detach raw futures and reject late results:** result correctness is insufficient;
  old futures, wakers, destructors, and source code could execute after Extension or epoch teardown.
- **Expose both legacy and vNext Query clients:** two cache identities and two executor doctrines
  would make invalidation, mutation handoff, documentation, and live-code safety ambiguous.

## Required Evidence and Gates

Alignment starts at `Not implemented`. ADR text, the current legacy cache, and U6's legacy executor
adaptation are not implementation evidence.

U21 may advance alignment only when all of these are true:

- `fret-query` contains no pre-vNext model-backed state, host-generic trait, `FrameId`, app global,
  `LegacyFutureSpawner`, raw
  future spawn, or unoriginated inbox path;
- a scoped `Resource<QueryClient>` resolves correctly for App, Workspace, and Window shadowing and
  rejects stale Resource generations;
- Query entries are generational Entities with precise placement dependency invalidation and no
  whole-client redraw fallback;
- observer attach, detach, rekey, placement/Window teardown, publication reuse, subtree cache hit,
  and skipped render frames have deterministic counts and never infer liveness from frame cadence;
- initial load, fresh attach, stale attach, background refetch with retained data, empty success,
  failure, retry, invalidation, explicit refetch, deduplication, replace cancellation, and stale
  completion fixtures pass;
- last-observer detach with active work, cache-fill policy, retention expiry, prefetch/pin leases,
  deadline scheduling, reattach-before-GC, eviction races, and 10,000-entry GC cost are measured;
- every fetch/retry/host trigger is a Task or Subscription, every completion carries full origin and
  generation identity, and terminal control cannot be evicted by data backpressure;
- source Extension replace/uninstall cancels and acknowledges all work, drops typed values before
  census zero, rejects old results, and restores only compatible code-free snapshots;
- Mutation success invalidates Query through public typed keys/namespaces without importing Query
  executor internals;
- a packaged external app implements one shared Workspace query, mounts one Entity in two
  Window-local QueryClient scopes with independent observers/results, performs explicit retry, and
  replaces the source using public APIs and documentation only;
- source-policy budgets for the legacy Query/Mutation lane reach zero and the legacy traits/types
  are deleted rather than aliased.

## Migration

1. Build the scoped QueryClient and pure cache policy behind new U21-only modules.
2. Add QueryDefinition/QuerySource Extension descriptors and owner-bound execution.
3. Add Entity entries plus placement-publication Query binding reconciliation with focused
   lifecycle tests.
4. Port Query behavior fixtures without reusing frame-based observer logic.
5. Migrate Mutation invalidation against typed Query keys.
6. Migrate first-party Views, examples, scaffolds, and docs to declarative `ViewCx::query` bindings.
7. Delete `use_query*`, Model-backed entries, app-global client lookup, unoriginated inboxes,
   `LegacyFutureSpawner` calls, and their static-policy allowances in one removal wave.

## Reference Evidence

- TanStack Query concepts: observers, freshness, fetch status, invalidation, and inactive-cache GC.
  These are behavioral references, not API authority.
- GPUI Entity and Subscription ownership:
  `repo-ref/zed/crates/gpui/src/{app/entity_map.rs,subscription.rs}`.
- Fret owner-bound async contract: ADR 0336 and
  `crates/fret-runtime/src/{task.rs,subscription.rs,task_group.rs}`.
- Current implementation to replace: `ecosystem/fret-query/src/lib.rs` and ADR 0225.
