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

Implementation status is maintained only in
[`IMPLEMENTATION_ALIGNMENT.md`](IMPLEMENTATION_ALIGNMENT.md). Execution state belongs to the
[active plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) and
[workstream](../workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json).

## Context

The pre-vNext Query cache proved typed keys, inflight deduplication, invalidation, retry, and
retention, but tied liveness to app globals, Model state, render cadence, and raw futures. Skipped
frames could look like unmounts, late-result rejection did not prove future/drop quiescence, and a
render hook secretly owned network lifetime.

Fret adopts TanStack Query's separation of freshness, observer activity, inflight work, cached
data, and garbage collection, but uses scoped Resources, Entities, placement publication, and
owner-bound work instead of React hooks or a global client.

## Decision

### QueryClient is one scoped Resource

`fret-query` remains one focused ecosystem crate containing pure cache policy plus a thin runtime
adapter. One `Resource<QueryClient>` owns one private cache:

- App scope shares across all workspaces and Windows;
- Workspace scope shares across that workspace's Windows;
- Window scope isolates entries and closes with the Window.

Nearest resolution and shadowing follow ADR 0335. Each placement binding remembers the exact
Resource slot generation and Window resolution stamp. Reattachment retires the old observer and
activates a newly resolved binding through one Window publication. There is no process global,
thread-local default, service locator, or facade-hidden client.

### Stable definition and structural key

`QueryDefinition<K, V, E>` declares a stable semantic ID, key/value schema versions, canonical key
encoding and diagnostic redaction policy, default freshness/retry/refetch/GC policy, and optional
code-free snapshot schema.

The definition contains no fetch closure. An Extension-owned `QuerySource` binds it to a fetch
factory in an owner/epoch registry after contribution commit. Two sources for one definition and
scope conflict unless an explicit Extension override selects one.

`QueryKey` is the definition ID plus canonical code-free key bytes and digest. Equality compares
bytes, not only hashes. `TypeId`, debug output, pointer identity, arbitrary `Hash` output, and
element identity are not stable Query identity.

### Cache entries are Entities

Each resolved key maps to one generational `Entity<QueryEntry<V, E>>`. The scoped client owns a
weak heterogeneous index; the Entity owns dynamic state and revision identity. Typed values and the
erased index remain epoch carriers and are never classified code-free merely because they use
`Any` or `Arc`.

A strong entry lifetime exists only while an observer, inflight fetch/retry, explicit prefetch/pin,
unexpired cached-data retention, or controlled teardown/snapshot lease requires it. Entry generation
and fetch generation are independent, preventing slot reuse or older completion from becoming
current accidentally.

### Observers are declarative and placement-owned

`ViewCx::query` declares a stable binding in the current Window draft. Its identity is the placement
plus structural Query key, with an additional stable coordinate only when one placement deliberately
uses multiple observer policies for the same key.

The private RAII observer controls cache/fetch liveness. It is publication machinery, not a field in
the View Entity and not a render subscriber. Rendering reads the Query-entry Entity through the
current placement attempt, so accepted updates use normal Entity revision invalidation.

Observer liveness never depends on frame IDs, render frequency, subtree traversal, or periodic hook
calls. Valid candidate reuse copies the binding. Rekeying or Resource-environment change stages a
new observer and retires the old one at the Window head swap. Detaching one placement cannot detach
another. `RenderOnce` has no observer lifetime and receives a snapshot or data as a property.

### Snapshot separates data and fetch state

`QuerySnapshot<V, E>` is immutable and exposes orthogonal information:

- last accepted data and timestamp, when any;
- last accepted error and timestamp, when any;
- data status: pending, success, or error;
- fetch status: idle, fetching, or paused;
- freshness/invalidation state and diagnostic generation/failure count;
- placeholder or initial-data status when applicable.

Background refetch keeps accepted data visible. Cancellation does not erase it. A failed refetch may
show previous data and the latest error. Empty domain data is successful data. Shared typed storage
remains owner/epoch accounted; snapshots expose no callbacks, executor handle, observer lease, or
mutable cache access.

### Fetches and completions are owner-bound

Each fetch/retry is an ADR 0336 `Task` under the Query entry and source Extension origin. Query code
submits only managed opaque send/local drivers, never raw futures or a legacy executor path.

Each completion identifies source origin/epoch, Query Resource slot generation, entry identity and
generation, and fetch generation. Runtime ingress validates origin and scope before typed dispatch;
Query admission then validates entry/fetch generations. Rejected payloads are destroyed under
census accounting and publish no invalidation.

Terminal control is independent of bounded result payload pressure. Driver exit, cancellation,
destruction, and inflight release use durable acknowledgement. The entry, not an individual
observer, owns shared work. Last-observer policy may keep it for cache fill or request cancellation,
but teardown always awaits acknowledgement.

### Freshness does not start work

`stale_time` classifies accepted data only. Work starts from a named trigger:

1. first attach without accepted data;
2. stale attach when attach-refetch policy permits;
3. explicit refetch;
4. explicit key/namespace invalidation when active-refetch permits;
5. declared retry after a classified failure;
6. opt-in host focus, reconnect, or interval Subscription.

Focus/connectivity are target capabilities, not globals in `fret-query`; intervals are owner-bound
Subscriptions, not frame counters. One entry serializes admission and deduplicates by default.
Replace mode cancels according to declared overlap policy; parallel mode, if supported, has an
explicit winner rule independent of completion order.

### Independent lifecycles and bounded GC

```mermaid
flowchart TD
    S[Scoped QueryClient Resource] --> I[Weak generational index]
    I --> E[Entity QueryEntry]
    P[Current View placement] -->|declarative binding| O[QueryObserver]
    O -->|strong lease| E
    E -->|owner-bound fetch| T[Task]
    T -->|origin + scope + entry + fetch generation| C[Completion admission]
    C -->|accepted revision| E
    C -->|stale/closed| D[Accounted destruction]
    E -->|invalidate readers| P
    O -->|detach| G{observer, inflight, or pin?}
    G -->|yes| E
    G -->|no| R[Retention deadline]
    R -->|reattach| E
    R -->|expire| X[Quiesce, evict, release]
```

GC uses monotonic deadlines and scheduled maintenance, not a per-frame full scan. Eviction requires
zero observers/prefetches/pins, acknowledged work, elapsed retention, no snapshot lease, and an
unchanged index generation. Cancellation precedes typed state release; timeout follows runtime
restart policy and is not successful GC.

### Extension and epoch teardown

Query client, source registry, cache entries, observers, Tasks, Subscriptions, result envelopes, and
snapshot leases are owner/epoch attributable. Source replacement closes admission, detaches host
triggers, cancels work, drains/acknowledges drivers, snapshots only declared code-free data, drops
typed values and source code, proves zero, then activates the replacement.

Typed `V` and `E` do not cross epochs by default. Optional codecs emit versioned code-free bytes;
restore validates definition/key/value schemas, scope attachment, and target epoch before decode.
An old cache hit is never proof that a typed value is reusable.

### Query and Mutation remain distinct

Query owns idempotent read identity, observation, freshness, cache, and refetch. Mutation owns one
explicit submit attempt and completion history. Mutation may invalidate typed Query keys/namespaces
after success, but is not a zero-retention Query and Query does not absorb submit semantics. Both use
the same owner-bound work and origin validation.

### Public vocabulary

The public Query surface is limited to `QueryClient`, `QueryDefinition`, `QueryKey`,
`QuerySnapshot`, focused options/policy enums, and `QuerySource`. Cache maps, entries, driver lanes,
deadline heaps, and registry IDs remain private.

The ordinary shape is declarative:

```rust,ignore
impl View for TodosView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<Self> {
        let todos = cx.query(&TODOS, &self.filter, QueryOptions::default());
        TodosPanel::new(todos)
    }
}
```

The helper stages a code-free placement binding and reads an Entity; it never retains render code,
creates a frame-cadence hook, or gives a stateless component an observer.

## Relationship to ADR 0344

ADR 0344 makes Query observer reachability placement- and publication-owned. The scoped cache still
owns Query-entry state, while the Window head activates observer binding together with UI and
dependency products. Entity revision remains the only render-subscriber path.

## Consequences

### Positive

- Observer lifetime follows publication, not render cadence.
- Cache reuse is independent of one component's mount cycle.
- Entity revision invalidates only current placements that read an entry.
- Fetch and host triggers participate in runtime quiescence.
- App/Workspace/Window caches are ordinary scoped configuration.
- TanStack-like behavior fits Rust Entity ownership without hook semantics.

### Costs

- Window preparation must reconcile Query bindings and inactive observers.
- Definitions/sources need stable IDs, schemas, and Extension ownership.
- Heterogeneous cache storage requires strict census accounting.
- Focus/connectivity refetch requires explicit host integration.
- Live-code retention requires deliberate codecs.

## Rejected Alternatives

- **Keep frame-based `use_query` and add epochs:** still conflates rendering with observer liveness
  and does not quiesce futures.
- **Copy a global-client React-hook API:** conflicts with scoped Resources, multi-window placement,
  and stateless components.
- **Store each entry as a Resource:** dynamic identity and last-owner release belong to Entity.
- **Make observers own fetches:** duplicates work and lets one observer cancel work needed by others.
- **Detach raw futures and reject late results:** ignores old future, waker, and destructor lifetime.
- **Expose legacy and vNext clients together:** creates competing cache identities and invalidation
  semantics.

## Risks and Mitigations

| Risk | Mitigation |
| --- | --- |
| Render gaps detach observers. | Bind liveness to current Window publication, never frame cadence. |
| Shared fetch is cancelled by one placement. | Make the entry own work; observers own only leases. |
| GC drops active typed state. | Require durable terminal acknowledgement and unchanged generations before eviction. |
| Cross-Window placement resolves the wrong cache. | Capture exact Resource slot and resolution stamp per binding. |
| Cached values survive a code epoch unsafely. | Default to drop; restore only versioned code-free snapshots under the new epoch. |

## Required Evidence

Alignment requires reproducible evidence that:

1. Scoped Query clients shadow and rebind correctly for App, Workspace, and Window without globals,
   frame IDs, raw futures, or legacy Model state.
2. Query entries are generational Entities with exact placement invalidation and independent entry/
   fetch stale-result rejection.
3. Attach, detach, rekey, skipped render, cache reuse, placement teardown, and Window teardown have
   deterministic observer counts independent of frame cadence.
4. Initial load, fresh/stale attach, background refetch, empty success, error/retry, invalidation,
   deduplication, replace cancellation, and stale completions preserve the snapshot contract.
5. Last-observer policy, active work, retention, prefetch/pin, reattach, eviction races, and large
   cache GC remain bounded and avoid per-frame full scans.
6. Every trigger is a Task or Subscription; terminal control survives payload pressure and all
   close paths acknowledge before typed drop.
7. Extension replacement rejects old results, reaches owner census zero, and restores only
   schema-compatible code-free snapshots.
8. An external multi-window app proves shared Workspace caching, independent Window-scoped clients,
   explicit retry, source replacement, and no legacy public surface.
