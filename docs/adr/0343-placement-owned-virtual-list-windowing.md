# ADR 0343: Placement-Owned Virtual-List Windowing

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "partially-aligned",
  "vnext_contract_domains": [],
  "supersedes": [],
  "amends": [],
  "amended_by": [
    "0344"
  ]
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Partially aligned

Date: 2026-07-15

Last amended: 2026-11-01

Decision owner: virtual-list data inputs, row-construction authority, prepaint window products,
placement-local invalidation, transactional membership, bounded keep-alive, and virtualizer failure
semantics.

Implementation status is maintained only in
[`IMPLEMENTATION_ALIGNMENT.md`](IMPLEMENTATION_ALIGNMENT.md). Execution state belongs to the
[active plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) and
[workstream](../workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json).

## Context

Virtual lists need windowed work, stable keys, measured extents, scroll anchors, pinned rows, and
bounded off-window reuse without rerendering an unrelated shell. A retained row/key/range callback
plus post-prepaint mini-reconciliation reaches those outcomes by creating UI outside normal View
rendering. It gives stateless elements hidden lifetime, lets cache-hit paths execute old code, and
requires a second membership/rollback system.

Replacing the callback with a `HandlerId -> AnyElement` would move code without removing the second
render entry point. vNext instead uses an explicit child Entity for independent state, code-free
prepaint products for geometry, exact placement invalidation, and normal View lowering for rows.

## Decision

### View rendering is the sole row-construction authority

Every row is constructed synchronously inside the owning `View::render` and enters the tree through
normal lowering. Layout, prepaint, paint, cache replay, events, teardown, and retained runtime paths
cannot call row builders or construct an element context.

The API has semantics equivalent to:

```rust,ignore
fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<Self> {
    cx.virtual_list(self.list_id, self.virtual_spec(), |index, key, cx| {
        self.render_row(index, key, cx)
    })
}
```

The row closure is borrowed/frame-local, called before render returns, and never required to be
`'static`. It consumes the latest matching code-free window product; every row uses ordinary
`IntoElement`; the lowered list holds created rows plus data, never a future factory. Initial render
uses a deterministic bounded window from extent policy, last known viewport, and kernel defaults.

### Entity state and placement occurrence are independent

Entity supplies state identity; each mounted occurrence has its own placement. A list that must
rerender independently from a shell is an explicit `Entity<ListView>` child. Scrolling one
occurrence dirties only its placement. Entity state update invalidates every current placement that
read it.

Mounting one list Entity twice creates independent viewport products, memberships, Window Resource
resolutions, and invalidation targets. `RenderOnce` gets no hidden Entity or list owner; a list
inside it belongs to the enclosing placement.

### Virtualizer inputs are code-free

The sealed input model is equivalent to:

```rust,ignore
pub enum VirtualKeys {
    Indices { len: usize, revision: DataRevision },
    Explicit { keys: Arc<[ItemKey]>, revision: DataRevision },
}

pub enum VirtualExtentPolicy {
    Measured { estimate: Pixels },
    Fixed { item_extent: Pixels },
    Known { item_extents: Arc<[Pixels]> },
}

pub struct VirtualListSpec {
    pub keys: VirtualKeys,
    pub extents: VirtualExtentPolicy,
    pub pinned_indices: Arc<[usize]>,
    pub overscan: VirtualOverscan,
    pub keep_alive_budget: usize,
}
```

Indices intentionally use positional identity. Lists preserving identity across insert/remove/
reorder/filter use finite unique explicit keys. `Measured` uses a positive estimate and committed
extent index; `Fixed` uses one positive extent; `Known` supplies one finite non-negative extent per
item. Pins are sorted, deduplicated, bounds-checked, and unioned with visible/overscan rows.

Invalid lengths, duplicate keys, invalid extents, out-of-range pins, or revision mismatch reject the
candidate before row code or membership changes.

### Prepaint publishes only a code-free window product

`VirtualWindowProduct` contains list/placement/publication coordinates, data/extent/viewport/frame
revisions, visible/overscan/requested ranges, normalized pins, anchor/correction data, change reason,
and whether current membership covers the requested range.

Prepaint computes and stages this product and may dirty the exact placement. It cannot publish
independently, construct rows, invoke handlers, mutate membership, mount/detach subtrees, create
contexts, or run mini-reconciliation.

```mermaid
flowchart LR
    A[Input, resize, extent, or data change] --> B[Code-free geometry state]
    B --> C[Prepaint computes window product]
    C --> D{Membership changed?}
    D -- No --> E[Replay current sealed products]
    D -- Yes --> F[Dirty exact placement]
    F --> G[Next normal View render]
    G --> H[Frame-local row construction]
    H --> I[Normal Window draft lowering]
    I --> J[One Window head swap]
    J --> E
```

When finalized geometry is sufficient and consumed scroll input moves visible rows outside the
current constructed window, input must dirty the exact authenticated current placement before the
next publication. Normal View rendering selects the rows against the latest code-free offset;
the request frame must not present the old membership and defer its repair to another frame.
Input still cannot construct rows or change membership. Prepaint remains the authoritative window
product calculation, including geometry changes first discovered after rendering. Changes coalesce
by list binding and revision. In-window transforms and clamped input need no additional row render.

### Bind list identity directly to placement

Lowering creates a sealed binding with stable list identity, placement/generation, Window
publication, projected node/boundary coordinate, membership, and spec revisions. Prepaint resolves
that direct binding, never a parent/cache-root search.

Rendering consumes a product only when binding, placement/publication generation, and revisions
match. Stale products are ignored and diagnosed. Placement detach invalidates its bindings; Entity
drop invalidates all placements. Late products cannot dirty a reused coordinate.

### One transactional membership index

Each committed list binding has an authoritative index containing ordered active key/index-to-root
membership, detached keep-alive membership and eviction order, data/spec/publication coordinates,
and extent/anchor state.

This is a facet of the `WindowBuildDraft`. Insert/remove/reorder/attach/detach/reuse stage with tree,
handlers, dependencies, and other membership; one Window head swap makes all current. There is no
fallback scan of frame instances, parent pointers, or retained subtrees. If index plus incoming
keyed rows cannot prove reconciliation, the candidate fails rather than repairing by scan or
runtime row factory.

### Detached reuse is bounded and code-free

A keep-alive bucket may retain sealed row subtrees containing node data, kernel state, resources,
and HandlerIds only. Normal reconciliation detaches eligible keyed roots into an explicit liveness
root; a later normal render may reattach after placement/publication, owner/epoch, data, key, and
compatibility validation. Eviction applies its code-free release batch exactly once.

The bucket never exceeds `keep_alive_budget`, including rollback. Prepaint cannot attach, detach,
reuse, or evict; those are normal lowering operations.

### Measurement, anchoring, and reveal are code-free

Layout commits extents to a sealed index and advances its revision. Measured lookup uses a bounded
prefix-sum or equivalent index and invokes no user code. Window products record stable anchor key/
index and local offset. Validated corrections preserve the anchor; disappearance uses a documented
nearest-survivor/start fallback.

Large logical row positions must not change visible glyph placement through cancellation of a
baseline already rounded into the content coordinate. Text painting can retain its baseline in a
local scene transform until the scroll/content translations compose. Such representation changes
remain part of measured scene and encoding work; they do not establish a zero-cost scroll path.

Programmatic reveal is a typed code-free request addressed to the binding and key/index. It updates
virtualizer state and invalidates the placement; it never invokes a row builder directly.

Every explicit reveal call mints one non-reused typed command identity from a stable handle
namespace and a monotonic per-handle sequence, independently of base scroll offset and revision
telemetry. A bound placement begins as an unpublished receiver and cannot consume a command that
predates its publication. After all author code for the frame has settled, the Window publication
registers every candidate placement with the handle's current command identity as its watermark
before the head becomes visible. Only later identities are eligible for that placement.

An exact placement carries its watermark and last-consumed identity across ordinary republication,
independently of whether extent or specification state can be adopted. A new placement registers a
fresh watermark and never inherits an older placement's command history. One shared command may be
consumed once by every placement that was already registered when the command was issued; repeating
an identical request creates a distinct command rather than relying on value equality or telemetry
revision. Replacing the handle starts a new command namespace and registers that namespace at the
same publication boundary, so sequence reuse cannot alias the retired handle's history.

Environment validity is separate from command-receiver continuity. A render seed records the exact
scoped Theme/font dependency identity used by its source publication. Even when item/spec revisions,
numeric font keys or extent revisions coincide, a different environment discards measured/known
extent snapshots and the old requested/rendered range. Normal authoring recomputes extents and a
bounded range from the current specification, with the previous viewport and offset only as hints.
The exact placement still inherits its receiver watermark and last-consumed command, preventing an
already-consumed reveal from replaying after Theme/font change. Archived and active row-kernel
handoff also requires an equal environment; rejected handoff leaves source custody to normal exact
retirement. Resource-bearing rows remain active-only until the separate service-release contract is
proven.

### HandlerId is never an element factory

Handlers may update Entity state and schedule rendering. No handler, Extension contribution, Task,
timer, accessibility action, or host completion returns `AnyElement`, `IntoElement`, a row tree, or
a retained row callback for direct mounting.

### Visible gaps do not authorize stale rows

Overscan, proactive input invalidation, and previous viewport data should keep ordinary scrolling
covered. If an unexpected jump/resize exceeds current membership, the frame clips to valid committed
rows, marks the exact placement dirty, and requests another frame. It never paints an old row under
a new key. Diagnostics distinguish covered, prefetch, and visible-gap transitions.

### Exact invalidation handoff

The lifecycle drains invalidations as a runtime-issued, borrowed batch containing one current
publication identity and the unique live placement IDs that requested work. A host or UI port may
inspect that batch only during the synchronous handoff; it cannot construct a batch from raw IDs or
widen it to another publication generation. Runtime membership is checked again before any author
code runs, and the UI product checks the same placement set before taking its root authoring route.
The current adapter may still use that exact batch to schedule a Window-level detached rebuild.
The runtime placement plan now validates the complete invalidated/preserved/retired partition before
prepare and carries eligible untouched siblings into the same detached candidate. Carried products
retain their exact attempt and dependency authority; physical Handler and source identities remain
stable while publication-local handler membership is rebound to the candidate. Candidate abort
leaves the old head and its physical custody authoritative, while one head swap makes only the new
membership reachable.

Every ordinary View placement now also owns one counted typed authoring route outside the code-free
publication product. Lowering binds the route to the exact runtime, Window, candidate publication,
placement, Entity, and Entity lifetime-domain origin. Invocation requires a fresh admitted render
attempt, revalidates the live placement owner and Entity, and enters a separate active-execution
lease; retaining the route does not keep the Entity alive. Initial batches, ordinary replacement,
Extension reconstruction candidates, close, shutdown, and reconstruction retirement carry or
release complete route sets under the same publication boundary. Target-map capacity is reserved
before a head commit, while candidate abort and recovery teardown release exact routes without
claiming rollback after visibility. Complete Window-root closures and the bounded nested closure
described below now consume this custody through the real publication transaction; unsupported
shell shapes still fall back to Window-root authoring before placement code runs.

Each current placement product now also retains one exact code-free authoring seed: its authored
element coordinate, Entity/placement binding, and outer interaction placement/lineage. Only the
current publication can mint the sealed snapshot that joins the complete seed catalog, canonical-key
identity, and exact VirtualList render seeds. A private move-only placement patch holds the current
counted route and target draft, validates the source head plus exact draft/attempt/Window coordinates
before author code, freezes the source descendant closure, and returns deterministic rebuilt, new,
and retired placement membership with fresh attempts, declarations, seeds, and nested routes. A
VirtualList patch preserves the exact offset, viewport, extent revision, key cache, and command
watermark while carrying the requested render window; it does not fabricate a post-layout visible
window before layout runs. Author error, coordinate rejection, panic, or dropping the detached patch
leaves the current head and current route unchanged. When the patched placement is the Window root
and its frozen source closure covers every current placement, the UI owner can now derive the exact
sibling cleanup guard from the target publication frame and mount one complete detached Window
candidate without invoking the Window-root authoring route again. The lifecycle adapter now carries
that complete candidate through the runtime's exact invalidated/retired placement plan, Handler and
Subscription preparation, external retention, one head commit, postcommit root-route reanchoring,
exact source retirement with the VirtualRow handoff, and source activation. The reused root route
remains source-anchored before visibility and moves only after the committed target proves the same
current placement and Entity; fresh nested routes become current before source retirement. A
lifecycle regression removes the outer typed-root route during two consecutive press-driven frames,
proving that the second placement-local invocation depends on the first reanchor rather than a
Window-level rebuild.

For a nested closure, the current product may additionally derive one sealed base-layer shell from
its code-free frame records. The tree and frame child topology, element identity, source closure,
and preserved placement partition are validated before the current placement route is taken. The
shell must contain exactly one physical source-subtree hole, no source-owned element may remain
outside that hole, and every preserved element must be uniquely reconstructible from the sealed
kernel vocabulary. The fresh placement patch fills that hole; preserved Handler and Subscription
identities remain under the runtime placement plan, while preserved interaction bindings,
canonical-key identities, and VirtualList products are copied into the detached candidate. The
same prepare, one-head-swap, route-reanchor, exact source-retirement, VirtualRow handoff, and
post-retirement activation sequence then publishes the result. Reversible author rejection keeps
the old head and exact invalidation retryable. A current overlay layer, multiple physical holes,
tree/frame disagreement, or an unsupported retained kind selects the full-root fallback before any
placement author code runs. Broader shell shapes retain that full-root fallback. Resource-bearing
rows remain active-only until an exact service-release receipt exists, so they cannot enter
service-free detached custody. Those are supported fail-closed boundaries rather than incomplete
U9c acceptance. Physical deletion of the migration-only retained callback/mini-reconcile path
belongs to U9b after consumer zero.

### Failure and teardown are transactional

Spec validation, row failure, or row panic publishes no partial tree, active/keep-alive membership,
extent, product, binding, handler/dependency segment, or attempt marker. Frame-local rows drain under
ADR 0342; staged resources retire as an aborted candidate; the previous Window head remains current;
diagnostics identify placement, binding, revision, and row.

Prepaint runs no user code. Calculation/invariant failure keeps the old head and may safely dirty the
placement. Teardown first invalidates bindings, then retires active and keep-alive roots, applies
release batches, clears indexes, and joins ADR 0336 census. Drop/release failure poisons teardown
without rolling back a newer head.

### Singular ownership

- `fret-core`: item/list IDs, ranges, extents, revisions, and diagnostics.
- `fret-runtime`: Entity and placement/publication identity, scheduling, owner/epoch validation, and
  carrier accounting.
- `fret-ui`: helper, sealed spec/products, prepaint calculation, direct binding/invalidation,
  membership index, keyed reconciliation, and keep-alive.
- ecosystem: list Views, rows, selection/tree/table policy, and data adaptation.
- renderer/hosts: consume committed products and input without constructing rows.

## Relationship to Other ADRs

This ADR replaces ADR 0177's retained callbacks and post-prepaint mini-reconciliation while
preserving its windowing, stable-key, bounded keep-alive, liveness, and behavioral goals. It narrows
ADRs 0334, 0336, 0342, 0327, and 0175 by requiring normal View row construction, recursive
code-free retention, sealed nodes, prepaint-only geometry, and exact placement invalidation. ADR
0344 makes list products and membership facets of one Window publication.

## GPUI and Flutter Comparison

Like GPUI, independently changing UI belongs to an independently dirty View/Entity. Fret is stricter
that row factories are frame-local. It keeps Flutter-like windowing, measurement, anchors, and
keep-alive outcomes but does not adopt child creation during retained layout, because View/Entity is
the sole component lifecycle.

## Consequences

### Positive

- All row construction has one call stack, owner, and rollback transaction.
- Explicit list Entities provide narrow high-frequency updates.
- Stateless components remain stateless.
- Prepaint and cache hits are code-free.
- Membership, keep-alive, liveness, and teardown use one authoritative index.

### Costs

- Window crossings rerender the list View instead of mounting rows from prepaint.
- Lists embedded in broad Views need explicit Entity promotion for isolation.
- Binding and product handoff add kernel machinery.
- Overscan and initial/jump behavior require performance tuning.
- Retained-host consumers require breaking migration.

## Non-Goals

- Preserving retained row callbacks or runtime mini-reconciliation.
- Table/tree/grid/selection/drag/sticky-header policy.
- Automatic Entity creation for every list.
- User code execution in prepaint.
- Painting stale rows to hide gaps.
- Freezing the private extent-index data structure.

## Rejected Alternatives

- **Keep callbacks with CodeLease:** still creates UI outside View render and pins code across frames.
- **Use `HandlerId -> AnyElement`:** makes the registry a second render entry point.
- **Give stateless lists implicit Entities:** creates hidden identity and hook-like teardown.
- **Rerender nearest cache root:** update granularity depends on incidental tree placement.
- **Create children during layout:** introduces a second component lifecycle.
- **Forbid keep-alive:** discards safe code-free reuse without solving a correctness problem.

## Risks and Mitigations

| Risk | Mitigation |
| --- | --- |
| View rerender misses a scroll deadline. | Proactively invalidate, velocity-size overscan, coalesce revisions, and gate visible gaps. |
| Authors keep lists in oversized Views. | Teach explicit `Entity<ListView>` and diagnose outer-placement renders. |
| Measurements cause churn. | Batch extents, threshold estimate error, coalesce once per frame, and preserve anchors. |
| Huge explicit key snapshots are costly. | Permit compact immutable shared storage while preserving exact key validation. |
| Keep-alive is incompatible after change. | Validate every generation/revision/kind coordinate or evict exactly once. |
| Rollback leaks rows/resources. | Stage all membership/resources and inject panics at every row position. |

## Required Evidence

Alignment requires reproducible evidence that:

1. Source policy reports zero retained row/key/range callback, post-prepaint element creation,
   HandlerId element factories, and mini-reconciliation APIs.
2. After prepaint begins, probes observe zero row builders, element contexts, factories, and direct
   mounts outside normal lowering.
3. Large keyed insert/remove/reorder/pin/measurement/keep-alive suites perform zero membership repair
   scans, frame-instance scans, parent walks, or subtree reconstruction.
4. Two placements of one list Entity have independent windows and indexes; placement geometry
   invalidates one, Entity update invalidates both, detach leaves the other current, and the outer
   shell remains unaffected.
5. Keep-alive never exceeds budget and every eviction releases exactly once, including panic,
   revision replacement, owner close, and Window close.
6. Fixed/known/measured extents cover invalid inputs, large jumps, resize, reveal, anchor loss,
   reorder, and large lookup without prepaint user code.
7. Standard scroll/reveal stressors produce no stale-key paint or wrong-row reuse and no warm-state
   visible gaps under the supported performance envelope.
8. Panic and teardown tests preserve the previous publication, reject late products, drain active/
   keep-alive roots, and block census proof on unproven release.
