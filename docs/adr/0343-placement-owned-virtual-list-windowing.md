# ADR 0343: Placement-Owned Virtual-List Windowing

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "not-implemented",
  "vnext_contract_domains": [],
  "supersedes": [],
  "amends": [],
  "amended_by": [
    "0344"
  ]
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Not implemented

Date: 2026-07-15

Last amended: 2026-07-28

Decision owner: virtual-list data inputs, row-construction authority, prepaint window products,
placement-local invalidation, transactional membership, bounded keep-alive, and virtualizer failure
semantics.

## Context

Fret needs composable virtual lists that can scroll, resize, reorder, pin rows, preserve measured
extents, and reuse off-window subtrees without rerendering an unrelated application shell. ADRs
0175 and 0177 established those performance and behavior goals.

The current retained-host implementation reaches them by storing three runtime callbacks:

- a key lookup closure;
- a row closure that receives a newly constructed `ElementContext` and returns `AnyElement`;
- a range extractor.

After prepaint derives a new window, a runtime-owned mini reconciliation path recovers those
callbacks from element-local state, constructs rows, mounts them below an existing retained cache
root, updates membership, and repairs liveness. The transitional implementation has removed its
direct `WindowFrame.instances` identity scan in favor of an indexed seed plus live-attachment
validation, but it may still inspect existing subtrees or retained parent relationships to make
that second rendering entry point work.

This path avoids a broad parent rerender, but it violates the vNext authoring model in ADR 0334:

- rows can be constructed outside `View::render` and normal lowering;
- a retained closure can create arbitrary UI after its owner has stopped rendering;
- stateless components gain hidden durable behavior and identity through element-local state;
- cache-hit frames can execute patch-domain row code;
- membership correctness depends on a second reconciliation algorithm.

Replacing the row closure with a `HandlerId` that returns `AnyElement` would preserve the same
architectural defect. The code would move into a registry, but the runtime would still have a
second place that constructs UI.

The clean vNext design uses View granularity for independence. Prepaint computes only code-free
window data. If that data requires different rows, it invalidates the exact mounted placement. The
next normal `View::render` constructs the rows, and the complete Window transaction commits their
membership with every other topology-dependent product.

## Decision

### 1. Make View rendering the only row-construction authority

Every virtual-list row is constructed synchronously inside the owning `View::render` call and
enters the retained tree through normal element lowering. No layout, prepaint, paint, cache replay,
event dispatch, retained-host reconcile, or teardown path may call a row builder or create an
`ElementContext`.

The taught API has semantics equivalent to:

```rust,ignore
fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<Self> {
    cx.virtual_list(self.list_id, self.virtual_spec(), |index, key, cx| {
        self.render_row(index, key, cx)
    })
}
```

The exact helper names may evolve. These properties are normative:

- the row closure is borrowed or frame-local and is invoked before `View::render` returns;
- the closure is never required to be `'static` and is never retained;
- the helper consumes the latest valid code-free `VirtualWindowProduct` for the list binding;
- every returned row follows the same `IntoElement` path as any other child;
- the rendered list element contains already-created rows plus code-free virtualizer inputs, not a
  future row factory.

An initial render without a previous window product uses a deterministic bounded initial window
derived from the extent policy, last known viewport when available, and kernel defaults. It does
not retain the row closure for later completion.

### 2. Use an explicit Entity boundary for state and an independent placement per occurrence

The Entity supplies state identity; each mounted occurrence supplies an independent
`RenderConsumerId`. If a large list must rerender independently from an application shell, the
application represents its state as an explicit `Entity<ListView>` and renders that Entity as a
child:

```rust,ignore
struct WorkbenchView {
    files: Entity<FileListView>,
}
```

A window crossing dirties the exact `FileListView` placement, not the `WorkbenchView` placement.
Mounting the same `Entity<ListView>` twice creates two independent viewport products, membership
indexes, Window Resource resolutions, and invalidation targets. Updating the Entity state still
invalidates every current placement that published a dependency on that Entity.

A `RenderOnce` or other stateless component does not receive a hidden Entity, hook store, or
virtual-list owner. A list authored directly inside it belongs to the enclosing placement attempt
and invalidates that placement. Authors who need independently mutable state promote the list to an
explicit Entity; the framework does not silently change component identity or lifecycle.

### 3. Make all virtualizer inputs code-free data

The kernel receives a sealed specification equivalent to:

```rust,ignore
pub enum VirtualKeys {
    Indices {
        len: usize,
        revision: DataRevision,
    },
    Explicit {
        keys: Arc<[ItemKey]>,
        revision: DataRevision,
    },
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

The exact storage types may be optimized, but the three key and extent variants and explicit
`pinned_indices` input are frozen.

`VirtualKeys::Indices` is valid when index identity is the intended identity. Inserting or
reordering before an index intentionally changes the row identity at that index. Lists that must
preserve row identity across insert, remove, reorder, expansion, or filtering use `Explicit` keys.
Explicit keys are finite, stable, unique within one revision, and retained as sealed `ItemKey`
values rather than arbitrary user objects.

Extent policies mean:

- `Measured`: use a finite positive estimate for unseen items and a code-free extent index for
  committed measurements;
- `Fixed`: every item has one finite positive extent, enabling direct arithmetic;
- `Known`: the caller supplies one finite non-negative extent per item for the current revision.

Pinned indices are sorted, deduplicated, bounds-checked, and unioned with the ordinary visible and
overscan window. They express membership needs such as an active sticky row or a temporarily
preserved interaction target. A callback-based range extractor is not part of the contract.

Invalid lengths, duplicate explicit keys, invalid extents, out-of-range pins, or a revision mismatch
reject the candidate transaction before user row code runs or membership changes.

### 4. Publish one code-free prepaint window product

Prepaint computes a `VirtualWindowProduct` from the current list binding, viewport geometry,
scroll offset, extent index, overscan policy, pins, and current data revision. The product contains
only code-free fields equivalent to:

- list binding, `RenderConsumerId`, placement generation, and `WindowPublicationId` coordinates;
- data, extent, viewport, and frame revisions;
- visible, overscan, and requested row ranges;
- normalized pinned indices;
- anchor and offset correction data;
- the reason for a change, such as scroll, resize, measurement, data revision, or programmatic
  reveal;
- whether the currently rendered membership covers the required visible range.

Prepaint stages the product in the current Window candidate and may directly invalidate the recorded
placement for a subsequent attempt. It may not independently publish the product, construct a row,
invoke a handler, mutate current child membership, mount or detach a subtree, create
`ElementContext`, or run a mini reconciliation pass.

```mermaid
flowchart LR
    A[Input, resize, or extent change] --> B[Code-free scroll and geometry state]
    B --> C[Prepaint computes VirtualWindowProduct]
    C --> D{Requested membership changed?}
    D -- No --> E[Replay committed sealed products]
    D -- Yes --> F[Dirty exact owning placement]
    F --> G[Next normal View::render]
    G --> H[Frame-local row construction]
    H --> I[Normal lowering into WindowBuildDraft]
    I --> J[One Window publication head swap]
    J --> E
```

An input path that already has enough code-free geometry may proactively invalidate the owning
placement before prepaint; prepaint remains the authoritative product calculation. Multiple changes
before the next render coalesce by list binding and revision.

### 5. Bind list identity directly to its owning placement

Normal lowering creates a sealed `VirtualListBinding` containing the stable list identity,
`RenderConsumerId`, placement generation, `WindowPublicationId`, node/boundary projection, current
rendered membership, and spec revisions. Prepaint resolves this direct binding; it does not search
upward for a cache root or infer ownership from retained parents.

When the placement rerenders, `ViewCx` reads only a product whose list binding, placement and
publication generations, and data/spec revisions still match. A stale product is ignored and
diagnosed. The render uses a bounded initial/current fallback and stages a fresh binding through
normal lowering.

Detaching a placement invalidates only its list bindings. Dropping the Entity invalidates all
remaining placements before another Entity can reuse the same numeric coordinates. A late prepaint
product fails closed and cannot dirty a new placement.

### 6. Commit membership through one transactional index

The normal lowering transaction owns an authoritative `VirtualMembershipIndex` for each committed
list binding. It records at least:

- rendered key/index to root-node identity;
- ordered active membership;
- detached keep-alive membership and eviction order;
- the data/spec revision, placement generation, and Window publication coordinate;
- extent observations and anchor coordinates needed by the virtualizer.

The index is a `WindowBuildDraft` facet. Insert, remove, reorder, attach, detach, and reuse stage this
index with the node graph, advertised bindings, handler segment, and dependency segment; the same
Window head swap makes all of them authoritative. There is no fallback scan of
`WindowFrame.instances`, no parent-pointer recovery, and no
retained subtree traversal to reconstruct list membership.

If the normal reconciliation algorithm cannot prove the old and new membership from the index and
incoming keyed rows, it rejects the transaction and records an invariant failure. It does not run a
repair scan or call a row factory from the runtime.

### 7. Keep detached subtrees bounded and code-free

A list may retain a bounded keep-alive bucket of detached row subtrees. Under ADR 0342, those
subtrees consist only of sealed node data, concrete kernel state, resource handles, and
`HandlerId` bindings. They contain no row closure or other executable code.

Keep-alive behavior is:

1. normal reconciliation detaches an eligible keyed subtree and inserts it into the authoritative
   bucket;
2. the bucket becomes an explicit liveness root and is unreachable from active layer roots;
3. a later normal View render for the same placement that includes the same valid key may reattach
   the subtree through keyed reconciliation;
4. placement/publication, owner/epoch, handler-binding, data-revision, and compatibility checks run
   before reuse;
5. eviction submits the subtree's code-free `KernelReleaseBatch` exactly once;
6. the bucket size never exceeds `keep_alive_budget`, including during failure rollback.

Prepaint may request a different window, but it does not attach, detach, reuse, or evict keep-alive
subtrees. Those operations occur only in the next normal lowering transaction.

### 8. Preserve measurement and scroll anchoring without callbacks

Layout publishes committed row extents into the list's sealed extent index. A changed measurement
advances an extent revision and requests prepaint/placement work through the list binding.
`Measured` window lookup uses an indexed prefix-sum structure or equivalent bounded algorithm; it
does not ask user code for an extent during prepaint.

The product records a stable anchor key/index and local offset when a data, extent, or viewport
change could move content. Normal list rendering and layout apply a validated code-free correction.
If the anchor disappeared, the kernel uses the documented nearest-survivor/start fallback and
records that outcome.

Programmatic reveal/scroll-to-item requests are typed, code-free requests addressed to a list
binding and item key/index. They update the virtualizer state and invalidate the exact placement;
they do not call a row builder directly.

### 9. Never use HandlerId as an element factory

`HandlerId` remains valid for row interaction bindings created during View render. It is not a
general element factory and cannot have a signature that returns `AnyElement`, `impl IntoElement`,
an element tree, or a retained row callback.

Registry code may update an Entity; a successful update automatically invalidates every current
placement that depends on it. Placement-local geometry and interaction state can target one
placement directly. The subsequent `View::render` constructs the UI. This separation is required
even when invoking a handler would appear cheaper than rerendering the list placement.

The same rule applies to Extension contributions, Tasks, timers, accessibility actions, and target
host completions: they may change owner-bound state and schedule rendering, but they cannot return a
row for direct runtime mounting.

### 10. Define visible-gap and frame-latency behavior

The virtualizer uses overscan, proactive input invalidation, and the previous committed viewport to
keep normal scrolling covered. If an unpredicted jump or resize makes the current membership
insufficient before the owning placement has rerendered, the current frame clips to valid committed rows,
publishes no wrong-key or stale row, marks the owning placement dirty, and requests the next frame.

The runtime never paints an old row under a new key to hide a gap. Diagnostics distinguish
`covered`, `prefetch`, and `visible-gap` transitions. A visible gap is a performance failure for the
standard scroll/reveal probes, but it does not authorize post-prepaint row construction.

### 11. Define failure, panic, and teardown semantics

Virtual-list rendering and membership changes are transactional.

If spec validation or a row closure fails or panics:

1. no partial tree, active membership, keep-alive membership, extent observation, boundary product,
   binding, handler/dependency segment, or placement-attempt marker is published;
2. already-created frame-local rows and advanced elements are drained under ADR 0342;
3. staged resource acquisitions are queued through aborted-candidate retirement;
4. the previous complete Window publication remains authoritative;
5. the failure is attributed to the placement, list binding, data revision, and row key/index.

A row panic cannot leave a newly attached prefix and an old suffix. The next retry begins from the
last committed state after the Entity/placement panic policy permits rendering again.

Prepaint runs no user code. An invariant failure while calculating or preparing a window product
keeps the previous complete Window head, emits a typed diagnostic, and invalidates the placement
when safe; it does not change membership.

Placement/Window/Entity-owner teardown first invalidates the affected list bindings so late products
fail closed, then retires active and keep-alive roots, submits code-free release batches, clears the
membership/extent indexes, and participates in the ADR 0336 census. A drop panic or release
accounting failure poisons teardown and prevents safe-point proof without rolling back a newer
Window head.

### 12. Keep crate ownership singular

The responsibility split is:

- `fret-core`: sealed item/list IDs, ranges, extents, revisions, and portable diagnostic values;
- `fret-runtime`: Entity state identity, placement/publication identity, invalidation scheduling,
  owner/epoch validation, and code carrier accounting;
- `fret-ui`: virtual-list helper, sealed specification and products, prepaint calculation, direct
  placement binding/invalidation, Window-publication membership indexes, normal keyed
  reconciliation, and keep-alive lifecycle;
- ecosystem crates: stateful list Views, row composition, selection/tree/table policy, and data
  adaptation;
- renderer/target hosts: consume committed products and input requests without constructing rows.

No ecosystem crate needs a private retained-host API to obtain local rerenders. It owns an explicit
list View Entity when it needs independent state, while every mounted occurrence receives an
independent placement automatically.

## Relationship to Other ADRs

This ADR normatively replaces these specific ADR 0177 decisions:

- storing `'static` host/key/row callbacks in element-local state;
- constructing or mounting rows from a runtime mini reconciliation after prepaint;
- keeping membership current without invalidating the owning View;
- the implementation-checklist items that require callback retention or retained-host reconcile on
  cache-hit frames.

It preserves ADR 0177's user-facing goals: prepaint-derived windows, stable keys, bounded
keep-alive, explicit liveness, coherent hit testing/semantics, local updates, and observable
attach/detach behavior. ADR 0177 remains historically useful, and ADR 0336 remains its primary
machine-readable amender; the callback and mini-reconcile strategy is no longer current contract.

This ADR also narrows:

- ADR 0334: only `View::render` and normal lowering construct rows; stateless components receive no
  hidden identity.
- ADR 0336: virtual-list retained products and detached subtrees are recursively code-free.
- ADR 0342: row elements are frame carriers, while committed list nodes and keep-alive subtrees use
  sealed static dispatch.
- ADR 0327: prepaint owns `VirtualWindowProduct`, but it schedules the exact placement instead of
  opening another build/reconcile phase.
- ADR 0175: prepaint window calculation remains, with explicit placement invalidation as its
  structural response.
- ADR 0344: list products, observers, membership, handler/dependency segments, and attempt markers
  share one Window publication, while geometry invalidation targets the exact placement.

## GPUI and Flutter Comparison

Fret adopts GPUI's most important granularity decision: independently changing UI belongs to an
independently dirty View/Entity, and frame-local element work does not justify a second application
component runtime. The ergonomic target is similarly local list updates without rebuilding an
unrelated shell.

Fret is stricter about row factories. A row builder executes only while the list View renders and
is not retained for later prepaint execution. This makes owner/epoch code lifetime and
single-render-entry reasoning explicit.

Flutter's sliver element tree can create and dispose children during its retained layout protocol.
Fret does not copy that mini component lifecycle because its public identity and authoring model is
View/Entity based. Fret keeps the useful sliver outcomes - windowed work, measured extents,
keep-alive, anchors, and local invalidation - while performing row creation through the one normal
View lowering transaction.

## Consequences

### Positive

- All UI construction has one call stack, one owner, and one rollback transaction.
- High-frequency lists remain independently renderable through an explicit Entity boundary.
- Stateless components stay genuinely stateless.
- Cache-hit and prepaint paths are code-free and safe across live-code epochs.
- Membership, keep-alive, liveness, and teardown use one authoritative index.
- Range, key, extent, and pin behavior becomes serializable and diagnosable.
- Replacing a row callback with a registry ID cannot silently preserve a second render system.

### Costs

- A window crossing rerenders the list View rather than mounting rows directly in prepaint.
- Large lists embedded directly in a broad View must be promoted to an explicit Entity to gain a
  narrow update boundary.
- The virtual-list helper needs a stable binding between `ViewCx`, previous window products, and
  normal lowering.
- Initial render and unexpected jump behavior require careful overscan and next-frame handling.
- Existing retained-host users and tests must migrate in one breaking slice.

## Non-Goals

- Preserving the current retained row callback API or runtime mini reconciliation.
- Defining table, tree, data-grid, selection, drag-reorder, or sticky-header policy.
- Making every small list an independent Entity automatically.
- Allowing prepaint to execute arbitrary user range, key, extent, or row code.
- Hiding stale or missing rows by painting them under different identities.
- Freezing the internal prefix-sum data structure before performance evidence.

## Rejected Alternatives

- **Keep retained row callbacks but add CodeLease:** the callback still creates UI outside
  `View::render`, pins code across frames, and requires a second rollback/membership algorithm.
- **Replace the row callback with `HandlerId -> AnyElement`:** code ownership improves, but the
  registry becomes a second render entry point and cache-hit prepaint still executes user code.
- **Give each stateless list an implicit Entity:** hidden identity changes `RenderOnce` semantics,
  complicates ownership/teardown, and recreates a hook runtime.
- **Always rerender the nearest cache root:** correctness is simpler, but update granularity depends
  on incidental tree placement and can rerender the whole shell. The explicit list View is the
  stable boundary.
- **Adopt Flutter-style child creation during layout:** it introduces another component lifecycle
  beside View/Entity and conflicts with frame-local code plus code-free retention.
- **Forbid keep-alive and recreate every row:** this is clean but needlessly discards code-free
  retained state and resource reuse during scroll oscillation.

## Risks and Mitigations

| Risk | Mitigation |
| --- | --- |
| View rerender adds latency at a window crossing. | Proactively invalidate from input when geometry is sufficient, size overscan from measured velocity, coalesce by revision, and gate visible gaps under scroll/reveal stressors. |
| Authors keep lists inside oversized Views. | Teach `Entity<ListView>` as the explicit high-frequency state boundary and expose diagnostics naming the placement and avoidable outer render count. |
| Measured extents repeatedly invalidate the placement. | Batch committed measurements, use bounded estimate error thresholds, preserve anchors, and coalesce one product/update per frame. |
| Explicit key snapshots are expensive for very large data. | Permit compact immutable key storage and revisioned shared slices; retain the same code-free semantics and duplicate-key validation. |
| Keep-alive state survives incompatible data or code changes. | Validate placement/publication generation, owner generation, code epoch bindings, data revision, key, and node-kind compatibility before reattach; otherwise evict with a release batch. |
| A visible jump exceeds overscan. | Clip rather than paint wrong rows, immediately dirty the list View, report `visible-gap`, and tune proactive invalidation from diagnostic evidence. |
| Transaction rollback leaks a partially built row. | Stage node membership and resources, commit atomically, and inject row panics at every position in active and pinned windows. |

## Required Evidence and Acceptance Gates

Implementation is aligned only when all of the following are true:

1. Production source-policy checks report zero `RetainedVirtualListHostCallbacks`, retained row/key
   callbacks, callback range extractors, and retained APIs equivalent to
   `virtual_list_keyed_retained*`.
2. After prepaint begins, runtime probes observe exactly zero `ElementContext` constructions, row
   builder calls, `AnyElement` factories, and direct row mounts outside normal View lowering.
3. Handler-registry checks report zero signatures that return `AnyElement`, `IntoElement`, or a row
   tree for runtime mounting.
4. A warmed 10,000-operation suite covering keyed insert, remove, reorder, pin/unpin, measured
   extent changes, and keep-alive reuse records zero membership fallback scans, repair scans,
   `WindowFrame.instances` scans, retained-parent walks, or subtree membership reconstruction.
5. Mounting one `Entity<ListView>` in placements A and B produces independent viewport products and
   membership indexes. Across 1,000 overscan-window crossings, scrolling A invalidates only A,
   scrolling B invalidates only B, Entity update invalidates both, detach A leaves B current, and an
   outer shell placement renders zero times because of those crossings.
6. Keep-alive active count is always less than or equal to `keep_alive_budget`, including row panic,
   data revision replacement, owner close, and window close. Every eviction releases resources
   exactly once.
7. Panic injection for the first, middle, last, and pinned row proves that no partial membership or
   extent product is published and the previous committed tree remains coherent.
8. Fixed, known, and measured extent suites cover empty lists, one item, duplicate/invalid inputs,
   large jumps, resize, scroll-to-item, anchor deletion, reorder, and 100,000-item lookup without
   invoking user code from prepaint.
9. Standard 60 Hz and 120 Hz scroll/reveal stressors report zero stale-key paint, zero wrong-row
   reuse, and zero `visible-gap` frames after warm-up. Any platform exception requires a named
   diagnostic bundle and cannot enable post-prepaint row construction.
10. Placement/Window/Entity-owner/epoch teardown rejects every late window product, drains active
    and keep-alive roots, and reaches ADR 0336 carrier/resource census zero; injected
    drop/accounting failure blocks the safe-point proof.

Required reproducible commands include focused `cargo nextest run` suites for virtual-list inputs,
window products, keyed reconciliation, keep-alive, panic rollback, and teardown; source-policy and
retained-zone checks; `python3 tools/check_layering.py`; and named scroll/reveal performance probes
that report placement render counts, window reasons, gaps, scans, attach/detach, and reuse.

## Current Evidence Requiring Replacement

The following current paths demonstrate the behavior to preserve and the architecture to delete:

- `crates/fret-ui/src/windowed_surface_host.rs` stores `RetainedVirtualListHostCallbacks`, including
  `'static` row/key closures and a range extractor.
- `crates/fret-ui/src/elements/cx.rs` exposes `virtual_list_keyed_retained*` construction and stores
  callbacks in element-local state.
- `crates/fret-ui/src/declarative/mount.rs` implements
  `reconcile_retained_virtual_list_hosts`, creates `ElementContext` after prepaint, invokes row code,
  and mounts children. Its former full `WindowFrame.instances` identity scan is deleted;
  `FrameElementRecordStore` now supplies a unique current-frame candidate that `UiTree` validates
  as live and attached. This indexed transitional lookup is not the target transactional
  `VirtualMembershipIndex`, and the retained mini-reconciliation path still requires replacement.
- `crates/fret-ui/src/tree/prepaint/virtual_list.rs` schedules retained-host reconciliation from
  prepaint window changes.
- `crates/fret-ui/src/declarative/tests/virtual_list/retained.rs` and
  `retained_virtual_list_reconcile_harness.rs` prove current cache-reuse, attach/detach, and
  keep-alive outcomes and should become parity/deletion evidence.
- current adopters include code-view and UI-kit list/tree/table surfaces; they must move row
  construction into their owning View and use explicit Entity boundaries where independence is
  required.

These implementations are replacement evidence only. Their performance outcomes do not make the
retained callback or mini-reconciliation doctrine part of vNext.

## References

- ADR 0175: `docs/adr/0175-prepaint-windowed-virtual-surfaces.md`
- ADR 0176: `docs/adr/0176-ui-tree-gc-liveness-under-view-cache-reuse.md`
- ADR 0177: `docs/adr/0177-retained-windowed-surface-hosts.md`
- ADR 0327: `docs/adr/0327-frame-pipeline-v2-and-view-boundaries.md`
- ADR 0334: `docs/adr/0334-public-authoring-and-element-lowering-v2.md`
- ADR 0336: `docs/adr/0336-owned-runtime-code-and-code-free-retention.md`
- ADR 0342: `docs/adr/0342-frame-local-advanced-elements-and-sealed-node-dispatch.md`
- GPUI list elements: `repo-ref/zed/crates/gpui/src/elements/list.rs`
- gpui-component VirtualList: `repo-ref/gpui-component/crates/ui/src/virtual_list.rs`
- Flutter sliver child lifecycle:
  `repo-ref/flutter/packages/flutter/lib/src/rendering/sliver_multi_box_adaptor.dart`
