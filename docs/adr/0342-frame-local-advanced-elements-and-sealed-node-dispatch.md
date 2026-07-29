# ADR 0342: Frame-Local Advanced Elements and Sealed Node Dispatch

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

Last amended: 2026-07-29

Decision owner: advanced Element lifetime, layout/prepaint carrier state, Canvas execution,
retained node representation, static kernel dispatch, code-free resource release, and frame-carrier
failure semantics.

## Context

ADRs 0334 and 0336 establish two requirements that the current UI runtime does not yet satisfy as
one architecture:

- advanced `Element` is a low-level escape hatch rebuilt through the normal View lowering path;
- retained UI products contain sealed data or stable generational IDs, never patch-domain code.

The current implementation instead has several overlapping execution doctrines:

- `Widget` is a retained behavior object with layout, event, prepaint, paint, semantics, command,
  measurement, scroll, and resource-cleanup hooks;
- `ElementHostWidget` translates a large `ElementInstance` enum back into those virtual hooks;
- Canvas prepaint and paint closures are cloned from element-local state on later phases and may
  survive the frame that created them;
- `ManagedSurface` exposes one general-purpose family of layout, prepaint, paint, event, command,
  availability, output, and hit-test hooks;
- boundary prepaint output can be stored as `(TypeId, Box<dyn Any>)`;
- resource destruction is delegated to `Widget::cleanup_resources` and therefore coupled to the
  retained behavior object.

These paths are individually understandable, but together they create a second object runtime
inside the declarative runtime. A node can retain behavior, arbitrary typed state, and cleanup code;
cache-hit phases can execute code that was not recreated by the owning View; and a new advanced
surface is encouraged to add another hook to `Widget` or `ManagedSurface`.

GPUI provides the cleaner advanced-element lifecycle: an `Element` carries associated layout and
prepaint state through one frame, and Canvas transfers the result of one `FnOnce` prepaint closure
to one `FnOnce` paint closure. Fret adopts that lifecycle, then adds the stricter owner/epoch and
code-free-retention rules needed for transactional live-code patching.

This ADR freezes the detailed carrier and dispatch contract. It is a breaking replacement for the
current retained `Widget`, Canvas hook-state, `ManagedSurface`, and erased boundary-output paths.

## Decision

### 1. Keep advanced `Element` exclusively frame-local

An advanced `Element` value exists only in the frame arena created by normal lowering. It is never
stored in a retained `Node`, element-state buffer, boundary cache, keep-alive bucket, queue, or
renderer product.

Every advanced element is attributed to the currently rendering owner and `CodeEpoch`. Its arena
slot owns a `CodeLease` before patch-domain construction or method execution begins. The lease
remains live until the element and every associated frame-local state value have been destroyed.
There is no uncounted gap between creating user code and registering its carrier.

The exact Rust spelling may evolve, but the lifecycle is equivalent to:

```rust,ignore
pub trait Element: Sized + 'static {
    type LayoutState: 'static;
    type PrepaintState: 'static;

    // request_layout creates typed state for this element in this frame.
    // prepaint consumes or borrows that state and creates the typed paint input.
    // paint consumes the remaining frame-local values.
}
```

`LayoutState` and `PrepaintState` are associated types, not `Any` entries. They may contain
patch-domain values and therefore share the element's owner/epoch lease and frame deadline. They
cannot be downcast from a retained store or reused by a later frame.

Framework-owned arena plumbing may erase a concrete type while dispatching the current frame, but
that erasure is itself a counted frame-local code carrier. It cannot cross frame publication or be
mistaken for a code-free retained product.

### 2. Use one phase transfer through the frame arena

Each advanced element follows one forward-only phase sequence:

```mermaid
flowchart LR
    A[View::render and normal lowering] --> B[Frame arena slot plus CodeLease]
    B --> C[request_layout]
    C --> D[associated LayoutState]
    D --> E[prepaint]
    E --> F[associated PrepaintState plus sealed products]
    F --> G[paint]
    G --> H[sealed ElementRecord and KernelReleaseBatch delta]
    H --> I[stage in WindowBuildDraft]
    I --> J[seal candidate and destroy frame carriers]
    J --> K[prepare inactive Window products]
    K --> L[one Window publication head swap]
    L --> M[cache may replay only current sealed products]
```

Phase state moves forward; no later phase reaches backward into an element-state map to recover a
closure or arbitrary typed value. A phase may stage only a sealed code-free product declared by the
kernel; it never publishes a retained product directly. Products become visible to retained nodes
and caches only with the complete Window publication defined by ADR 0344.

If a phase requires patch-domain code after a cache decision, the cache is invalid for that work.
The runtime invalidates the exact `RenderConsumerId` and obtains a new frame carrier through normal
rendering of that placement.

### 3. Make Canvas a one-shot prepaint-to-paint element

Canvas uses the GPUI-shaped execution contract:

```rust,ignore
canvas(
    move |bounds, cx| -> T {
        // Prepare frame-local geometry and resource requests.
    },
    move |bounds, state: T, painter, cx| {
        // Emit portable scene products once.
    },
)
```

Both closures are `FnOnce` values owned by the frame-local Canvas element. Prepaint produces the
associated state `T`; paint consumes `T` and its paint closure in the same frame. Neither closure is
cloned into element-local state, retained behind `Arc<dyn Fn>`, or recovered by node identity on a
later frame.

Canvas still uses the normal layout, clip, transform, opacity, effect, hit-test, and scene-order
contracts. It does not introduce an immediate renderer or platform escape. Prepared text, path,
SVG, image, and other GPU-facing resources are represented in the committed product by code-free
handles and explicit ownership deltas.

A paint-only convenience may supply a trivial prepaint closure. It remains the same one-shot
carrier contract rather than a second retained callback API.

### 4. Retain records and concrete kernel state, not behavior objects

A retained `Node` contains only fields equivalent to:

```rust,ignore
struct Node {
    record: ElementRecord,
    local: KernelLocalState,
    handlers: KernelHandlerBindings,
    children: KernelChildren,
}
```

The types are kernel-owned and sealed:

- `ElementRecord` is an exhaustive code-free description of the node kind, style, semantics,
  resource references, stable identities, and portable phase products;
- `KernelLocalState` is a concrete enum/struct family for built-in runtime state such as scrolling,
  text editing, focus, selection, and virtualization indexes;
- `KernelHandlerBindings` stores `HandlerId` and sealed route/kind/signature metadata under ADR
  0341, and those coordinates are reachable only through the same `WindowPublicationId` as the
  node;
- child and index fields use stable runtime IDs and code-free data.

The retained graph contains no `Widget`, `Box<dyn Widget>`, downstream implementation of a node
behavior trait, callback closure, `TypeId`-keyed user state, `Box<dyn Any>`, or user-defined drop
logic. The public advanced `Element` trait is not the retained node interface.

### 5. Dispatch node lifecycle with exhaustive kernel matches

Layout, prepaint replay, paint replay, event routing, semantics, command availability, and teardown
dispatch on sealed kernel enums with exhaustive `match` expressions. The compiler must identify a
new retained node kind that has not defined its lifecycle behavior.

Shared private helpers are allowed, but there is no object-safe lifecycle supertrait and no vtable
stored in a node. In particular, the production runtime deletes:

- `trait Widget` and every `impl Widget`;
- `Box<dyn Widget>` or equivalent retained behavior erasure;
- `ElementHostWidget` as a universal retained dispatcher;
- `ManagedSurfaceProps`, `ManagedSurfaceHooks`, and all `ManagedSurface*Cx` types;
- `CanvasPaintHooks` and retained Canvas closure state.

Specialized mechanisms become named kernel variants and focused data protocols. A viewport, text
editor, virtual list, Canvas, image, or scroll surface does not earn arbitrary hooks merely because
another phase needs a feature.

### 6. Preserve downstream extensibility through data and frame code

Static retained dispatch does not make Fret closed to advanced integrations. A downstream advanced
element may:

- run typed layout/prepaint/paint code in its current frame carrier;
- compose ordinary framework elements;
- emit sealed scene, hit-test, semantics, layout, and resource products supported by the kernel;
- bind behavior through owner/epoch `HandlerId` values and concrete contexts;
- use an explicit typed `ExtensionPoint` whose retained contribution is code-free.

It may not install a new retained node vtable, add an arbitrary lifecycle hook, store a callback in
a generic custom node, or preserve private Rust state by type erasure. A genuinely new retained
capability requires a new kernel data protocol and an exhaustive lifecycle implementation. That is
an intentional architectural review point, not an extensibility defect.

This split keeps common customization cheap while making new runtime authority visible. Most
custom drawing remains downstream code; only a new retained mechanism changes the kernel.

### 7. Replace universal `ManagedSurface` with focused protocols

`ManagedSurface` is deleted rather than renamed. Existing uses are classified by the capability
they actually need:

| Existing need | Replacement contract |
| --- | --- |
| Custom scene emission | Frame-local Canvas or another advanced `Element`. |
| Viewport/GPU embedding | Named `ViewportSurface` data plus target-host resource IDs. |
| Prepaint geometry output | A sealed typed `KernelFrameProduct` variant. |
| Event or command behavior | `HandlerId` plus the concrete ADR 0341 context. |
| Hit-test participation | Sealed hit-test shape/mask data. |
| Resource lifetime | Code-free resource ownership plus `KernelReleaseBatch`. |
| Domain policy | A View/Entity or ecosystem component, not a kernel hook. |

There is no generic `set_output<T>`, `output<T>`, arbitrary hook bag, or context that combines
layout, paint, event, command, and resource authority.

### 8. Seal retained frame and boundary products

Every retained frame or boundary product belongs to a closed kernel product family. Product
identity is a typed enum variant or a dedicated concrete slot, never `(TypeId, Box<dyn Any>)`.

A product definition must state:

- its owner (`Window`, `RenderConsumerId`, `ViewBoundary`, node, or renderer stage);
- the `WindowPublicationId` plus placement/frame/revision coordinates that make it current;
- whether it is replaceable, replayable, or single-frame only;
- its code-free resource closure;
- its invalidation and teardown behavior.

Unknown variants fail closed during decoding or replay. Caches do not downcast user values, invoke
factories, or call a product-specific destructor.

The first concrete boundary-scene member of this family is
`BoundarySceneFragmentProduct`. It owns:

- a declared planned-entry count;
- code-free `BoundarySceneFragmentEntry` values;
- and an ID-to-entry index built once before publication.

`BoundarySceneFragmentProduct::try_new` rejects duplicate fragment IDs, empty `SceneChunk` values,
and a planned-entry count smaller than the number of retained chunks. Paint performs exact ID
lookup rather than a scan or downcast, and each chunk carries the resource/scope closure used for
resource touches. A producer that cannot construct the replacement calls
`CanvasPrepaintCx::clear_scene_fragment_product`; this explicit fail-closed step prevents an old
product with the same prepaint key from being reused after construction failure.
Canvas prepaint returns a sealed `BoundarySceneFragmentEntry` directly; the public, storable
`CanvasSceneCapture` scratch carrier is deleted. VirtualList remains a separate dedicated
`VirtualListPrepaintWindowOutput` slot because its window/membership protocol is not a
scene-fragment protocol. Its production path begins against the real paint-cache key and clears
only that concrete slot before every attempt, so same-key early returns cannot retain stale state or
erase an independent sealed scene product.

A boundary-local product is not a Window render product. It cannot prove that it contains every
ordered root, layer, clip, effect, or other contribution to a Window frame. The kernel therefore
must not aggregate or publish it as an authoritative `SceneChunkManifest`. The old
`UiTree::scene_chunk_manifest`, `UiFrameCx::scene_chunk_manifest`, and bootstrap UI manifest hook
are deleted. Ordinary UI intentionally selects explicit `FlatCompat` until U12/U18 introduce a
complete Window-level producer. Pixel output remains on the existing complete flat scene; only the
chunk-native performance closure is deferred.

### 9. Release resources through code-free batches

Retained resource ownership is represented by sealed handles and counts. Node replacement,
subtree removal, cache eviction, keep-alive eviction, and window teardown compute a
`KernelReleaseBatch` containing only code-free resource operations. The appropriate service port
consumes the batch exactly once.

Resource release does not require reconstructing an element, retaining a `Widget`, invoking user
code, scanning scene operations, or consulting `Any` state. A Window candidate stages acquisition
and release closure together. The head swap publishes the acquisition side without executing a
release batch; aborted candidates and superseded publications are released later through the
panic-isolated retirement path.

Batch identity and node/product generations make duplicate application detectable. An unknown
handle, underflow, or duplicate release poisons the teardown transaction under ADR 0336 instead of
silently leaking or continuing with a false census zero.

### 10. Make cache hits code-free by construction

A layout, prepaint, paint, boundary, or scene cache hit may only:

- validate code-free keys and revisions;
- replay sealed kernel products;
- touch declared resource handles;
- update code-free diagnostics and usage counters.

It executes zero patch-domain callbacks, factories, destructors, trait-object methods, or erased
state adapters. A cache entry that would need any such execution is stale and causes the owning
placement to render. Cache reuse never extends a frame carrier's lifetime.

This rule applies recursively: a code-free parent cache cannot hide a child product that contains
code. Cache closure is proven from the full retained product graph, not only its root type.

### 11. Define failure, panic, and teardown semantics

Frame work is one facet of the ADR 0344 Window transaction. Until the Window head swap, newly
lowered records, phase products, handler bindings, dependency products, membership indexes, and
resource acquisitions are detached staging values.

If element construction, request-layout, prepaint, paint, or normal lowering panics:

1. no tree topology, record, child membership, boundary product, advertised binding, handler or
   dependency segment, cache entry, or placement-attempt marker is published;
2. staged code-free resource acquisitions are converted into an aborted-candidate retirement batch;
3. every remaining arena slot is drained under an individual unwind boundary;
4. the previous complete Window publication remains authoritative;
5. the exact placement receives a typed failure/diagnostic according to the runtime panic policy.

A panic while dropping a frame carrier is not treated as successful destruction. The runtime
records the owner, epoch, arena slot, carrier category, and panic outcome; keeps a census blocker;
poisons the teardown transaction; and refuses `OldEpochZeroProof` or live-code safe-point issuance.
Other slots and code-free release batches are drained best-effort under separate unwind boundaries.
If the carrier cannot be proven destroyed, restart is required.

Successful commit only swaps the Window head and queues the old publication. It does not execute a
release batch or user destructor. Normal Window, placement, Entity owner, and epoch teardown first
blocks new frame leases, waits for active Window transactions to finish or fail, retires committed
membership and release batches outside the commit gate, drains frame arenas, and only then asks ADR
0336 for census zero. Detaching one placement does not destroy its Entity; dropping the Entity
invalidates all of its placements. Dropping a retained node never runs downstream code.

### 12. Keep ownership boundaries explicit

The crate responsibility split is:

- `fret-runtime`: owner/epoch leases, carrier census, poison state, registry IDs, and safe-point
  proofs;
- `fret-ui`: frame arena, advanced `Element`, sealed node/product schemas, static dispatch,
  detached Window candidate construction, inactive publication preparation, and release-batch
  production;
- `fret-core`: portable code-free geometry, input, semantics, scene, and resource identifier values;
- renderer and target hosts: consume sealed render products and resource batches through explicit
  ports; they do not execute UI element code;
- ecosystem crates: author Views, stateless components, advanced frame-local elements, and policy;
  they do not implement retained node lifecycle behavior.

No integration crate may reintroduce a `Widget` compatibility layer or a catch-all surface hook.

## Relationship to Other ADRs

This ADR is the normative detailed follow-on for the advanced-element portions of ADRs 0334 and
0336:

- ADR 0334 remains the owner of public View/RenderOnce authoring and the single lowering path; this
  ADR defines the low-level `Element` carrier after that path is entered.
- ADR 0336 remains the owner of code classification, owner/epoch census, and safe-point proof; this
  ADR defines the UI frame carrier and retained-node categories that must satisfy it.
- ADR 0341 remains the owner of UI handler registration and invocation; this ADR permits only its
  code-free `HandlerId` bindings in retained nodes.
- ADR 0327 remains the owner of named frame phases and View boundaries; this ADR replaces erased
  phase state and products with typed frame-local state and sealed retained variants.
- ADR 0141 keeps its Canvas rendering, resource-safety, and composition goals; this ADR replaces
  retained Canvas hooks with the one-shot prepaint-to-paint lifecycle.
- ADR 0343 applies this carrier model to virtual-list row construction and retained membership.
- ADR 0344 requires every sealed product, handler binding, dependency product, and membership index
  to stage in one Window candidate; only the Window head swap publishes them, and retirement owns
  later release/destruction.

These are narrower follow-on constraints. ADR 0336 remains the primary machine-readable amender of
ADRs 0141 and 0327, and ADR 0341 remains the primary machine-readable amender of ADRs 0334 and 0336.

## GPUI Comparison

Fret adopts GPUI's strongest low-level shape:

- `Element` is an advanced path rather than the ordinary component vocabulary;
- layout and prepaint use associated typed state;
- Canvas transfers a typed prepaint result into one paint call;
- frame work is rebuilt instead of retaining application component objects.

Fret deliberately goes further at the retention boundary:

- every patch-domain frame carrier has an owner/epoch `CodeLease`;
- retained nodes use sealed static dispatch rather than arbitrary retained behavior objects;
- retained handler behavior is an ID into a validated registry;
- caches are recursively code-free and cannot extend closure lifetime;
- drop panic and resource release participate in a provable census-zero transaction.

The added machinery pays for Subsecond-style live-code safety and extension teardown without
changing the clean user-facing element lifecycle.

## Consequences

### Positive

- Advanced-element ergonomics and lifecycle become comparable to GPUI.
- There is one retained runtime, not a declarative tree wrapped around retained behavior objects.
- Cache hits cannot accidentally execute old code.
- New kernel authority is visible in exhaustive schemas and matches.
- Canvas and custom surfaces remain expressive without a universal hook object.
- Resource release is deterministic, code-free, and testable independently of node behavior.
- Associated types replace runtime downcast failures for layout and prepaint state.

### Costs

- The existing `Widget` hierarchy and `ElementHostWidget` must be deleted in one coordinated
  migration.
- Text input, scrolling, Canvas, viewport, semantics, command, and test helpers need concrete
  kernel dispatch implementations.
- Downstream integrations that relied on `ManagedSurface` must select a focused protocol.
- Frame-arena unwind accounting and transactional resource staging add kernel complexity.
- Closed retained schemas require deliberate framework work for genuinely new mechanisms.

## Non-Goals

- Defining component policy or domain-specific Canvas models.
- Making renderer or platform objects available to ordinary Views.
- Stabilizing the exact internal enum variant names before implementation.
- Preserving source compatibility with `Widget`, `ManagedSurface`, or retained Canvas hooks.
- Allowing arbitrary third-party retained node behavior through plugins.

## Rejected Alternatives

- **Keep `Widget` as a private implementation detail:** private vtables still retain behavior,
  couple cleanup to code, and let cache-hit phases execute an old epoch. Visibility does not change
  the lifecycle.
- **Keep `ManagedSurface` but restrict its contexts:** the hook bag remains a second runtime and
  accumulates capabilities as each advanced surface needs one more exception.
- **Store associated state as `Box<dyn Any>` between phases:** downcasting hides ownership and
  lifetime errors until runtime and makes it easy to retain patch-domain values across frames.
- **Retain Canvas closures but tag them with CodeEpoch:** epoch tags detect staleness but still pin
  old code, complicate safe points, and execute outside the owning View render transaction.
- **Permit downstream `dyn NodeBehavior` implementations:** this restores open-ended retained code
  and makes exhaustive teardown, cache closure, and live-code proof impossible.
- **Release resources from `Drop` implementations:** destructor execution would again depend on
  retained Rust behavior and could not be replayed, audited, or recovered as a code-free batch.

## Risks and Mitigations

| Risk | Mitigation |
| --- | --- |
| The sealed kernel becomes a large monolithic match. | Split each phase into focused modules over the same exhaustive `KernelNodeKind`; do not split ownership through traits. Add variant-coverage compile tests and size dashboards. |
| Advanced users perceive reduced extensibility. | Keep frame-local `Element` public and capable, document sealed product protocols, and add typed ExtensionPoints only for demonstrated retained data needs. |
| Transactional staging increases frame allocation. | Use reusable typed arenas and small inline product variants; gate allocation count and p95 phase time against the pre-refactor baseline. |
| A custom element requires state across frames. | Put durable state in its owning View/Entity or scoped Resource; retain only sealed runtime state and HandlerIds. |
| Resource rollback double-releases or leaks. | Use generation-tagged acquisitions and exactly-once batch application tests across commit, rollback, cache eviction, subtree removal, and window close. |
| Panic cleanup itself panics. | Isolate each arena slot and release-batch application, retain a census blocker, poison the transaction, and require restart when zero cannot be proven. |
| Exhaustive dispatch regresses a specialized hot path. | Benchmark per-phase p50/p95 and retain specialized direct branches inside the static dispatcher when evidence justifies them. |

## Required Evidence and Acceptance Gates

Several U9 carrier conversions are implemented. Text-input insertion filters are now the closed
`TextInputFilterSpec` descriptor in both declarative props and retained `TextInput` state. The
former `TextInputInsertFilter` and IMUI `InputTextCustomFilter` callback surfaces are deleted, and
normal text, clipboard, primary-selection, IME commit, accessibility value mutation, and platform
UTF-16 replacement paths share the same value transform.

Boundary prepaint and scene replay no longer use generic `(TypeId, Box<dyn Any>)` products.
`BoundarySceneFragmentProduct` is the only retained boundary-scene carrier; Canvas and
`ManagedSurface` no longer expose generic `set_output<T>`/`output<T>` or typed scene-fragment
transport. Code Editor lowers `RowSceneReplayPlan` to the sealed indexed product during prepaint and
does exact row-ID lookup during paint. `SceneChunk` supplies the resource closure. Docking keeps
only cross-frame panel sizes in Window-owned domain state. Layout and prepaint compute only the tab
layout data they consume, so the complete paint input is built once per frame; paint still rebuilds
one `DockSpaceLayoutSnapshot` until this ADR's associated frame-state arena is implemented. Minimap
reads laid-out child bounds without a phase product; VirtualList uses a dedicated concrete slot
rather than the erased carrier. The boundary product remains local replay evidence, never complete
Window-frame coverage;
ordinary UI therefore stays on explicit `FlatCompat` until U12/U18.

Element child collection now allocates its `Vec<AnyElement>` on the active authoring call stack.
The former Window-owned vector pool, take/restore methods, retained-memory diagnostics, frame
counters, bundle-analysis projections, and implementation-only pool tests are deleted. This is an
intentional correctness-first allocation tradeoff: a future optimization must use the typed,
epoch-bounded frame arena required by this ADR and prove carrier destruction before safe point. It
must not recreate a Window-owned advanced-element container.

Arbitrary element state no longer has a lag ring. State may move only from the immediately previous
frame into the current frame, either through normal element access or an explicit view-cache
membership product. A completely unrendered frame makes the value unreachable and the next frame
boundary destroys it; a later element with the same key cannot resurrect it. The node/debug-identity
reclamation setting is now named `node_gc_lag_frames` and has no state-lifetime authority. Current
diagnostics and memory reports no longer expose the deleted lag implementation.

Pointer gesture classification is the first concrete state family removed from the generic public
element-state store without becoming retained node state. A Window-scoped, short-lived
`UiTree::pointer_gestures` ledger owns code-free snapshots keyed by exact `(PointerId, MouseButton)`
and participating `NodeId`. Each snapshot contains the four down-time hit classifications plus the
owner-space down position required by gesture policy. Down records without requiring a hook,
matching Up takes one owner, and top-level real Up and Cancel cleanup remove every relevant owner
even when capture stops dispatch or a hook panics. `Pressable` uses this ledger for its default
down-to-up activation transaction, including focus suppression and movement tolerance, instead of
retaining the private `PressablePressTracking` value in generic element state. If a terminal handler
panics, cleanup also removes capture for that pointer before unwind resumes; normal PointerUp keeps
its explicit component-owned capture lifetime. Cancel clears every button only for that pointer;
synthetic capture-switch Cancel does not end the physical gesture. Rebinding to a different Window
clears the ledger. Owners remain valid only while continuously reachable from the active input
forest, so child detachment, base-root replacement, visible or hit-testable layer deactivation, and
a newly active blocking overlay prune invalid owners. Same-kind PointerRegion or Pressable cache
hits preserve entries. A direct PointerRegion/Pressable kind transition or element-identity rebind
cancels the old ledger owner and any pointer capture owned by that node; leaving Pressable also
clears its exact Window pressed target. The node-kernel extraction guard restores the kernel before
a panic resumes. The public `PointerRegionState` carrier is deleted. Material indication keeps
visual pointer origin in
recipe-owned `IndicationRuntime` and installs explicit PointerRegion observers instead of reading
kernel state. This is a tracer, not final static dispatch: production `Node::widget` is replaced by
the sealed `NodeKernel::Element` carrier, while `Widget`/`ElementHostWidget` and final
`ElementRecord` matches remain migration debt.

Layout-query regions are the first former element-state family moved completely out of the generic
`(GlobalElementId, TypeId) -> Any` carrier. A private `LayoutQueryRegionStore` owns only a sealed
`LayoutQueryRegionRecord` keyed by `LayoutQueryRegionId`. Its rendered/candidate buffers implement
the same consecutive-frame lifetime rule as the target kernel, while
`ViewCacheBuildBoundaryFrame` retains an exact, code-free list of region IDs for cache hits. Cache
membership comes only from the final accepted `AnyElement` tree or authoritative mounted
`WindowFrame`; constructor call order cannot retain a filtered-out region. Cache reuse replays those
IDs directly, filters stale records, contributes an inner cache hit to every active ancestor cache
scope, and preserves independently reusable nested boundary products when an outer cache skips
authoring. Retained virtual-list reconciliation replaces both element and region membership from
the authoritative post-reconcile `WindowFrame` subtree, including newly attached or keep-alive
rows, instead of preserving the pre-reconcile visible window. Diagnostics read the typed store, and
a region absent for a complete frame cannot resurrect its old revision when the same element key
returns. The current mounted-subtree walk that preserves nested products is explicit partial
alignment until U9 replaces it with a complete scan-free membership product.

Action-route fallback membership is a separate code-free product rather than an incidental field on
`ViewCacheBuildBoundaryFrame`. The private `ActionRouteFallbackRootStore` retains sealed
`ActionRouteFallbackRootId` values for any accepted mounted element. Parent cache hits touch that
membership while walking the mounted subtree, so an ordinary container remains an explicit
fallback root across repeated reuse without rerunning authoring code; cache keys still replay only
for actual `ViewCache` elements. This walk remains partial alignment until the complete scan-free
cache product owns all descendant membership.

View-cache typed-state membership carries explicit element-identity versus owner-scoped-slot
provenance. Final accepted element membership and authoring parent edges filter both forms before
the cache product commits: arbitrary raw state requires its exact element identity, while a
synthetic slot follows only its accepted owner scope. Cache-hit replay preserves that distinction
when it enters a retained-row scope, preventing nested retention owners from broadening lifetime.
The remaining `TypeId` key and rendered/candidate `Any` state are still U9 migration debt.

`SelectableTextState` now demonstrates the target concrete-kernel replacement. It is crate-private
and lives in a dedicated `elements/runtime/kernel_state.rs` two-generation store, while view-cache and retained-row products carry only
the sealed `KernelStateMembership::SelectableText` discriminator plus stable element identity.
Cache-hit membership inheritance is deliberately separate from state promotion: the mounted live
topology first rejects detached members, current-frame root resolution fences A-to-B rebinds, and
only an accepted membership can move state into the next generation. Missing topology clears the
candidate membership, stale rendered roots cannot compete with a current owner, and set-backed
membership keeps replay linear. Retained membership cannot create a partial current product before
complete rendered-product replay. Paint-cache replay and nested cache hits join the same exact owner
products. Regressions cover resolver rejection, missing and forgotten topology, absent-root rebind,
paint-cache promotion, inner-hit propagation, and retained-product replay ordering. A production
source gate rejects legacy generic access, type aliases, and ordinary or UFCS
`TypeId::of::<SelectableTextState>()`; the remaining generic state families and hook carriers still
prevent full U9 alignment.

`VirtualListState` is the second complete kernel family removed from the generic maps. Its private
`virtual_list/state.rs` definition uses the same two-frame membership protocol across authoring,
layout, prepaint, paint, cache replay, and retained reconciliation. Its measurement engine is now a
concrete `IndexedMeasurements` product and the sole retained owner of stable item keys, measured
sizes, padding/gap values, and a Fenwick prefix-sum index. Count derives from the indexed sizes
rather than a parallel outer-state scalar, and data-version reconfiguration commits keys, known
measurements, and the final prefix index in one pass. Mode transitions treat measured layout sizes
as a distinct provenance: entering measured mode clears fixed/known sizes, while measured keyed
reorders retain actual layout results. The former `virtualizer::Virtualizer` stored estimate and key
callbacks inside cross-frame options, so `fret-ui` no longer depends on that callback-bearing
carrier. Public `VirtualListOptions` may still accept frame-local author callbacks, but none enter
`VirtualListState` or its cache membership. At this checkpoint the source gate rejected every
legacy generic access or `TypeId` path for the first two migrated state families.

`ScrollState` is the third concrete kernel family. It is crate-private and lives in its own
two-frame store, while every layout, paint, semantics, event, and retained replay path reaches it
through one specialized accessor. `KernelStateMembership::Scroll` records only stable element
identity, so accepted view-cache and retained-subtree products can promote the state without
recovering `Any`, `TypeId`, or user code. The recursively sealed graph includes its intrinsic
measurement cache and code-free `ScrollHandle` state. It now lives in private `scroll/state.rs` and
also owns the former generic measure cache, layout probe cache, last authoritative extent, and
deferred-probe DTO. Those values share the one Scroll membership instead of registering three more
legacy type kinds. Focused regressions prove one-frame grace followed by deterministic eviction,
non-resurrection, cache-hit replay, retained-membership filtering, and per-frame probe expiry while
both generic maps remain empty. The source
gate now rejects legacy generic access and `TypeId` dispatch for all three migrated state families.
Each family also carries an exact production-reference inventory digest, so a helper factory,
inferred generic, or macro wrapper cannot introduce a hidden legacy route without explicit policy
review.

`ScrollbarState` is the fourth concrete kernel family. It is crate-private and stores only
per-element hover and thumb-drag values in its own two-frame store. Pointer event and paint paths
use one specialized accessor, while `KernelStateMembership::Scrollbar` lets accepted view-cache
and retained-subtree products preserve ordinary-frame interaction continuity without touching the
generic maps. These values are intentionally distinct from shared scroll offset and measurement
state: they do not enter the R34 interaction snapshot and must reset during a structural epoch
rebuild. Focused regressions prove deterministic eviction, non-resurrection, cache replay, and
retained-membership filtering. The production-reference inventory and legacy-access gate apply to
all four migrated state families.

Retained virtual-list rows use an independent rendered/candidate product store rather than borrowing
the view-cache build stack. Candidate state accesses distinguish exact element identities from
owner-scoped slots, and candidate identities carry parent edges. Final element membership commits
only the reachable identity closure and its scope-owned synthetic slots; a
constructed-and-discarded branch cannot retain state or claim identity liveness. Accepted elements
seed that closure even when an advanced
`AnyElement::new` root has no authored parent edge. A non-empty accepted set also authorizes its
retention boundary; an empty replay authorizes nothing and cannot extend boundary or slot state.
Replay first revalidates the exact element set, then touches state, identities, typed regions, and
accepted hook membership. Observations are deliberately excluded from the synthetic row product.
Normal authoring uses the active nearest `ViewCache`; post-layout mini reconciliation uses the
mounted list host, avoiding writes to an already-finalized cache fingerprint. Detached-period
dependency freshness remains open under ADR 0343; this checkpoint does not claim that the
post-prepaint callback path is the final virtualizer architecture.

`tools/check_code_retention_zones.py` now validates 131 unique exact retained fields, eighteen
retained owners, two exact temporary debts, zero incomplete-owner coverage debts, and forty-five
removed production identifiers across 6,870 Rust files. It additionally freezes four migrated element-state
families against legacy generic access, `TypeId` dispatch, and production-reference inventory drift.
Zero-debt mode correctly rejects the two remaining debts. The code-free
`LayerInteractionLastRequest` generic-state mailbox is also deleted rather than moved into another
retained store. Preview dispatch returns the exact start node's stack-local prevented
`DefaultActionSet`; mouse and delayed-touch callers consume
`DefaultAction::ClearFocusOnOutsidePress` directly, while Escape retains no unused outcome. The
receipt crosses neither a frame nor a Window publication boundary. The `SceneChunk` graph and all
fifty retained `TextInput` fields are fully recursively classified. All 76 `WindowElementState`
fields now
have exact owner-ledger coverage: 74 close over code-free values and the remaining `rendered_state`
and `next_state` fields stay visible as the two exact temporary debts. Retained borrowed references
are rejected, so identity-diagnostic source filenames are copied into `Arc<str>` at the retention
boundary instead of preserving `&'static str`. Exact standard-library container resolution accepts
`RefCell`, `Mutex`, `AtomicUsize`, and public collection defining-module spellings without allowing a
local `std` module or a qualified non-standard path to impersonate them; generic arguments remain
recursively analyzed, so a trusted container cannot hide a callback. `Cow` is resolved through
exact, aliased, glob, and qualified standard-library paths and rejected as borrowing; same-named local
types are analyzed by nominal identity. Import provenance is item- and brace-scope-aware, so imports
inside a function, sibling module, or nested module cannot authorize an unrelated field, while valid
inline-module imports and aliased `Drop` implementations retain their own scope. Trusted container
names are derived from the exact export registry instead of maintained in a second list. Lookup
proceeds from the innermost lexical layer outward, including glob-before-outer-import
precedence, and the same scoped resolver protects generic-state aliases and migrated-state
references. Inline module declarations contribute nominal surfaces, while a declaration in an
unrelated block cannot shadow a retained owner. `Drop` implementations are indexed by resolved
trait identity through local aliases and cross-module re-exports. Exact zones/debts also classify
their retained-owner field automatically, and the resulting recursive analysis is reused once.
Production `Node` now retains a sealed `NodeKernel::Element` containing concrete
`ElementKernelState`; no production behavior trait, trait implementation, or trait object remains.
The independent `#[cfg(test)] TestNodeBehavior` trait keeps focused mechanism probes out of the
shipping graph. All 26 `Node` fields and the complete `ElementKernelState` data graph are recursively
classified, so owner coverage is zero. The old `ElementHostWidget`, production `Widget`, and
zero-consumer `ResizableSplit` identifiers are tombstoned, and focused command routing is named
`CommandScope::FocusedNode`. Every production `NodeKernel` phase entry now enumerates its sealed
variant explicitly. The deleted `dispatch_node_kernel` macro is a production tombstone, and a
token-aware source rule rejects wildcard arms in the kernel owner so a future variant cannot inherit
implicit lifecycle behavior.
`ElementKernelState` now has an explicit retained-owner split: an exact `ElementRecord` owns stable
identity plus exhaustive `KernelElementKind`, `KernelLocalState` owns concrete interaction state,
and `KernelPhaseProducts` owns caches, resource handles, transforms, and derived phase flags. The
retention ledger locks both the record's two fields and the outer owner's three fields. Node creation
and reuse install the record together with the indexed element projection; same-identity kind
replacement does not impersonate an identity rebind, while a changed identity advances the binding
generation. The former callback-capable `ElementRecord` is explicitly `FrameElementRecord`, and
phase entry rejects any frame identity or kind that disagrees with the retained record. One
exhaustive retained-kind capability table now projects the first two sealed routes for command,
command-availability, and platform text-input entry: `KernelCommandRoute` and
`KernelPlatformTextInputRoute`. The dedicated `command.rs` module
projects only route-selected typed current-frame props after retained/frame identity and kind
agreement. `platform_text_input.rs` selects only the exact retained TextInput or TextArea local
slot, failing closed when that slot is absent. The same typed frame projection authorizes
`TextInputRegion` query, edit, and post-paint snapshot hooks, so a stale Region frame cannot revive
capability after the retained kind changes. Source policy forbids either module from falling back
through `universal_element_instance(...)`. An exact production-wide reference inventory freezes
that dispatcher plus both raw frame-record accessors and follows explicit aliases and local
re-exports; sibling-helper extraction therefore requires an audited inventory update. Platform
text-input capability is a retained-kind fact rather than a layout-derived phase flag. This still
justifies partial alignment only: the retained record does
not yet contain final style, semantics, handler, or portable-product payloads; the other explicit
`NodeKernel` phase families still delegate to the universal inherent-method dispatcher. Remaining
static record-payload routing, `CanvasPaintHooks`, the remaining `ManagedSurface` hook carrier,
element-local `Any` state, code-free release batches, and a complete Window-level render product
remain open.

The mechanism baseline binds this contract replacement to this ADR. Its contract digest moves from
`ee9b12e3535bd9000bf63955bae6e15d241b08ff3d0977db152f55aa45b1e15f` to
`97d090438df584ec1dbb960c3b5e651ca4857e046cd730e6da79b7b0c9566aea` without lowering the
`fret-ui` mechanism minimum of 995 tests. Six tests that asserted generic outputs or partial-frame
manifest behavior are replaced by five sealed-product and lifecycle gates:

- `canvas_prepaint_publishes_code_free_fragment_without_claiming_frame_coverage`;
- `scene_fragment_product_rejects_invalid_build_inputs`;
- `sealed_boundary_products_are_destroyed_with_removed_boundary`;
- `sealed_boundary_products_reset_when_prepaint_key_changes`;
- `virtual_list_prepaint_product_follows_production_key_and_node_lifecycle`.

The later state-lifecycle replacement moves the mechanism baseline contract digest from
`97d090438df584ec1dbb960c3b5e651ca4857e046cd730e6da79b7b0c9566aea` to
`72e35475393353d016ae3cdc3448be1f897f55c53e2c00d567c5cd0b3cc91d0b` without lowering the
995-test minimum or test count. It replaces the two tests that endorsed lag retention with
`element_state_does_not_resurrect_after_one_unrendered_frame` and
`unrendered_element_state_drops_at_the_next_frame_boundary`; the existing view-cache state test
continues to prove explicit reuse.

The typed layout-query slice raises the protected inventory from 997 to 999 tests and moves the
mechanism contract digest from
`72e35475393353d016ae3cdc3448be1f897f55c53e2c00d567c5cd0b3cc91d0b` to
`322415727ea954005a3e4a3450a915fc441c6f797d29545a27f28651d7b746f4`. It adds direct
cache-reuse and discarded-region regressions and deliberately strengthens the existing retained
virtual-list oracle with exact typed membership, nested propagation, deterministic removal, and
diagnostics assertions. No test is deleted or renamed and no prior assertion fingerprint is
removed, so comparison recognizes the transition as a strict strengthening and requires no
behavior-relaxation control.

The adjacent action-route lifetime correction raises the protected inventory from 999 to 1,000
tests and moves the mechanism contract digest from
`322415727ea954005a3e4a3450a915fc441c6f797d29545a27f28651d7b746f4` to
`4a117ea5a100aa252dc240d414ed2760e838d4b607f09f035bf5450b505819f5`. The additive
`non_view_cache_action_route_fallback_root_survives_parent_cache_hits` regression proves an
ordinary container remains current through three parent-cache hits while the authoring closure runs
once. No prior test name or assertion fingerprint is removed.

The retained-row and view-cache provenance correction keeps the protected inventory at 1,000 tests
while strengthening the retained virtual-list oracle. It moves the mechanism contract digest to
`ae0430c77cb6edeabaef5a5159b9924bc393f132c0b4963772f96054dbe18594`. The oracle now binds exact
retained element membership, element-versus-slot state provenance, mounted observation ownership,
typed regions, action hooks, real command dispatch, and a public raw element root with no authored
parent edge. Additive runtime DropProbe regressions prove discarded state is absent from both direct
and ViewCache-to-retained products while accepted raw and scope-only slot state survives. The real
keep-alive regression authors a discarded raw state once, verifies two no-access release frames,
then proves deterministic destruction across detach, rebuild, and reattach. A replay with no valid
element releases all boundary-owned state. No previous test or assertion fingerprint is removed.

The Window gesture-ledger tracer and lifecycle hardening raise the protected inventory from 1,000
to 1,008 tests and move the mechanism contract digest to
`be38b1b8a541254b6ae14f9120e949db90a18d7adbee996a8e8e283fc912ae13`.
`pointer_down_snapshot_survives_consecutive_view_cache_hits` proves that an up-only handler receives
the exact matching classification after two cache-hit boundaries. The retained-kind and actual
rebind regressions prove only the affected owner is pruned. Terminal cleanup covers exact
pointer/button Up cleanup, pointer-wide Cancel cleanup, and capture-stop cleanup; removal preserves
other owners on the same gesture. `widget_restores_before_panic_resumes` proves extraction cleanup
before unwind resumes. No previous test name or assertion fingerprint is removed.

The lifecycle follow-up raises the inventory to 1,012 tests and moves the mechanism contract digest
to `c17766061165c00af60bdf6bef01100a8b7ac4f0cd27d0787c4bf78cb7cc214c`.
The added regressions prove Window rebinding clears all gesture owners, active-input topology changes
cannot reuse detached or occluded owners, terminal cleanup removes both the ledger entry and stale
pointer capture after a real handler panic, and
multiple pointer/button streams remain exact. The capture-stop oracle now also proves the skipped
inner hooks never run. No prior test name or assertion fingerprint is removed.

The sealed `NodeKernel` carrier and retained-compatibility exit keep the protected inventory at
1,012 tests and move the mechanism baseline contract digest from
`c17766061165c00af60bdf6bef01100a8b7ac4f0cd27d0787c4bf78cb7cc214c` to
`41b4eec5fa740f5979174d2c9556f82c72e320b384071bb8abdf6ee5c11f9db0`. The transition refreshes
the `widget_restores_before_panic_resumes` oracle that names the internal access API: the test now
calls `with_node_kernel_mut`, while its panic-resumption and restored-access assertions are
unchanged. It also replaces the compatibility-only `FixedSplit` layout probe with
`declarative_flex_registers_viewport_roots_without_widget_fallback_solves`, preserving the
no-widget-fallback assertion on the shipping declarative path. The former
`compat-retained-widgets` feature and `FixedSplit` surface are deleted; the one in-tree example now
uses a vertical declarative `Flex`. The manifest binds this reviewed surface reduction to this
Accepted ADR rather than treating a renamed test or deleted compatibility island as an unreviewed
baseline relaxation.

The non-owning text-input, text-area, and resizable-panel lifetime regressions raise the protected
inventory from 1,012 to 1,015 tests and move the mechanism contract digest from
`41b4eec5fa740f5979174d2c9556f82c72e320b384071bb8abdf6ee5c11f9db0` to
`f91104a347be9533e28676f25c025d6c5103b3bab083ffe6ec7c1583ccdaf8d8`. They prove that a retained
node rebinding from model A to model B cannot expose or mutate A's state, that releasing B's final
strong owner rejects subsequent interaction, and that active drag capture is cleared at both
boundaries. These are strictly additive regressions and remove no prior test name or oracle
fingerprint.

The leased-model terminal-event regression strengthens the existing resizable-panel oracle without
changing the 1,015-test inventory. It proves that both pointer-up and pointer-cancel end capture
before model access and that a post-cancel move cannot resume the old drag. The mechanism contract
digest therefore advances from
`f91104a347be9533e28676f25c025d6c5103b3bab083ffe6ec7c1583ccdaf8d8` to
`f1dacb5700c5ae72f1ca0213e8a9434362f636d4a3d2d8830d5d22f5452e07b6`; no protected test name or
prior assertion fingerprint is removed.

The code-free legacy-global observation migration keeps the 1,015-test inventory and 995-test
minimum unchanged. It refreshes only the `global_change_invalidates_observers` and
`cached_layout_query_region_replays_typed_membership_without_rebuilding` source oracles: the first
asserts the runtime-issued retained identity and the second asserts the same ID inside cached
membership. The contract digest therefore advances from
`f1dacb5700c5ae72f1ca0213e8a9434362f636d4a3d2d8830d5d22f5452e07b6` to
`f815444572a736fff14013feb6b6aa991e4c0e7c985fef4ebba61de7f7ea6a57`. No protected test name,
test count, minimum, or prior assertion family is removed.

The replacement-Application isolation regression raises the protected inventory from 1,015 to
1,016 tests while keeping the 995-test minimum unchanged. It proves that a retained observation
from a retired Application cannot alias the first differently typed global registered by its
replacement. The process-unique `LegacyGlobalId` allocation changes the contract digest from
`f815444572a736fff14013feb6b6aa991e4c0e7c985fef4ebba61de7f7ea6a57` to
`ff4ba7c56c5363bee2837085dfc092d73d1da8a353639aafa1dbf67cac94f58d`; no prior protected test
name or oracle assertion family is removed.

The U9 cache-boundary checkpoint refreshes the assertion fingerprints for
`cached_layout_query_region_replays_typed_membership_without_rebuilding`,
`retained_virtual_list_host_updates_window_without_rerendering_view_cache_root`, and
`retained_virtual_list_keep_alive_reuses_detached_items_when_scrolling_back`. The refresh records
the exact current source shape after the sealed membership/index implementation; it adds no test
name, lowers no minimum, and removes no prior assertion family. The previous committed digest
`ff4ba7c56c5363bee2837085dfc092d73d1da8a353639aafa1dbf67cac94f58d` therefore advances to
`e6990ccf8ccb7a79caf3a1a1f8a6f54dc4f0515d9bbd5e8c670e8fb44e4d71b6`.

The Pressable gesture-ownership checkpoint adds
`pressable_pointer_up_snapshot_survives_multiple_rendered_frames` and
`pointer_down_snapshot_resets_across_direct_gesture_owner_kind_transition` without deleting or
weakening a prior oracle. The first proves that down-time classification and the two-pixel activation
tolerance survive two ordinary rendered frames, with a three-pixel negative control. The second
proves both direct PointerRegion-to-Pressable and Pressable-to-PointerRegion transitions on one
retained `NodeId`; the new kind inherits no snapshot, capture, or pressed target. The source gate
retains the removed `PressablePressTracking` tombstone and additionally rejects every generic
element-state access in Pressable dispatch unless the call resolves to `PressableActionHooks`, even
through an accessor alias. The protected inventory grows by two tests and the contract digest
advances from
`e6990ccf8ccb7a79caf3a1a1f8a6f54dc4f0515d9bbd5e8c670e8fb44e4d71b6` to
`37888ee6283a82d24eafe427ffebd8bfba390afa6cdaf015905802fd31907edf`.

The TouchPan gesture-ownership checkpoint adds
`touch_pan_tracks_threshold_delta_capture_and_terminal_cleanup` and
`touch_pan_survives_same_owner_kind_and_cancels_on_direct_kind_transition`, while the integration
inventory adds `virtual_list_touch_pan_survives_rerenders_and_cancel_clears_capture`, without
deleting or weakening a prior oracle. Together with the strengthened Scroll journey, these tests
prove that typed Scroll/VirtualList ledger entries survive ordinary rendered frames, preserve
threshold and delta semantics, report capture ownership, rerender the VirtualList visible range,
clear on physical terminals, and cannot cross a direct owner-kind transition. The source gate
retains the removed `TouchPanScrollTracking` tombstone, prohibits every direct or aliased generic
element-state access in scroll dispatch, and fingerprints every production reference to the generic
accessor family so a sibling helper cannot bypass the file boundary. The protected inventory grows
from 1,018 to 1,021 tests and the contract digest advances from
`37888ee6283a82d24eafe427ffebd8bfba390afa6cdaf015905802fd31907edf` to
`4c9a4651a8b10cb4cbed7e8c0cf5be1bdd86577fa8e19b51426525e2635a6c25`.

The layer-interaction receipt checkpoint preserves those oracles, adds
`layer_interaction_delayed_touch_outside_press_prevent_default_keeps_focus` and
`layer_interaction_observer_receipt_ignores_ancestor_prevent_default`, and strengthens the existing
mouse and Escape regressions without deleting an assertion. The protected inventory grows from
1,021 to 1,023 tests and the contract digest advances to
`00c4f4d8a99df3cc298d60af30ff22e4dad276251073d2d6824185772af2daca`.

The production-behavior quarantine checkpoint keeps all 1,030 protected UI mechanism tests and the
995-test minimum. It replaces the test-only `Widget` implementation boundary with
`TestNodeBehavior`, moves behavior-probe model ownership to non-owning `ModelId` fields, deletes the
zero-consumer `ResizableSplit`, and leaves every assertion-level fingerprint intact. Exactly 229
tests replace one full-body fingerprint apiece because their harness structure names the new
test-only boundary; no test, assertion fingerprint, fixture case, or threshold is removed. The
mechanism baseline transition is therefore explicitly bound to this Accepted ADR from
`146ad9bdf41b5700b42a739c2c5ccf7c63192fb6f6803c08b8c9f03eed5e63e2` to
`2c73b6f39ce002bf78a0a00978e764dd1a65f330cc435aab6ded4c8d236f090d` rather than weakening the
full-body control-flow oracle.

The retained-record spine raises the protected inventory from 1,030 to 1,032 tests by adding exact
kind-transition and non-element rejection regressions. Renaming the callback-capable frame carrier
and its lookup helpers to `FrameElementRecord` refreshes twenty-two full-body fingerprints whose
test logic and assertions are otherwise unchanged; no protected name, assertion fingerprint,
fixture case, threshold, or minimum is removed. The mechanism baseline transition is explicitly
bound to this Accepted ADR from
`2c73b6f39ce002bf78a0a00978e764dd1a65f330cc435aab6ded4c8d236f090d` to
`8ab1b0150e6dde7afc5a57e29107191c4e72adffa866aac88dcb5f91d3e88fb3`.

The first static retained-kind phase checkpoint raises the protected inventory from 1,032 to 1,034
tests by adding cross-kind local-slot isolation and stale-Region hook/snapshot regressions. The
additive stale-capability regression in `host_widget.rs` remains outside the current mechanism-
baseline source domains, while the complete `fret-ui` library corpus grows to 1,336 tests. No
protected test, assertion fingerprint, fixture case, threshold, or minimum is removed. The
mechanism baseline transition is explicitly bound to this Accepted ADR from
`8ab1b0150e6dde7afc5a57e29107191c4e72adffa866aac88dcb5f91d3e88fb3` to
`0037d1375a84483f68a4ff3cfd191d8965dcda1a206a1d4fb4b6db7b41398bd2`.
Retention policy also binds the architectural change directly: both route enums are sealed, their
shared capability table exhaustively classifies `KernelElementKind`, the command and platform-text
modules may not call the universal instance dispatcher, and the three universal frame-access
identifiers have an exact production reference inventory.

The earlier branch-level `[change_control]` entry historically bound the U9 comparison point
`72e35475393353d016ae3cdc3448be1f897f55c53e2c00d567c5cd0b3cc91d0b` to the Accepted
`FixedSplit` compatibility removal. The historical text above preserves that prior review trail;
the current `[change_control]` table cumulatively binds the retained-record spine and first static
retained-kind route transitions.

Implementation is aligned only when all of the following are true on production, non-test paths:

1. Source-policy checks report zero definitions or uses of `trait Widget`, `impl Widget`,
   `Box<dyn Widget>`, `ManagedSurface*`, and `CanvasPaintHooks`.
2. Retained-zone checks report zero callback closures, behavior trait objects, user `TypeId` state,
   or `Box<dyn Any>` in `Node`, boundary, cache, keep-alive, queue, and renderer-product graphs.
3. Frame-carrier census returns zero after a normal frame, a fully reused cache-hit frame, every
   injected phase panic, View close, window close, and owner/epoch teardown.
4. A 10,000-iteration test alternating every sealed node kind through insert, replace, cache,
   detach, reattach, and remove observes exactly one release for every acquired resource and zero
   duplicate/unknown releases.
5. Cache-hit probes execute exactly zero patch-domain functions and create exactly zero
   owner/epoch code leases.
6. Panic injection at element construction, request-layout, prepaint, paint, prepare, carrier drop,
   retirement, and release-batch application proves that no partial node/product publication occurs.
   Commit instrumentation instead proves one head swap with no allocation, callback, destructor, or
   `Result`. A drop panic must retain a census blocker and prevent safe-point proof.
7. Static kernel dispatch p95 for the representative UI Gallery, text-editing, scrolling, and
   Canvas phase probes regresses by no more than 5% from the recorded pre-migration baseline; any
   accepted exception names the phase and evidence bundle.
8. Compile-fail fixtures prove that associated state cannot enter a retained product, concrete
   handler contexts cannot become `'static`, and downstream crates cannot implement or construct a
   retained node behavior interface.

Required reproducible commands include focused `cargo nextest run` suites for frame carriers,
resource lifecycle, Canvas, dispatch, and panic injection; the retained-zone/source-policy checks;
`python3 tools/check_layering.py`; and the named performance probes with committed baseline keys.

## Current Evidence and Remaining Replacement

The following paths show the implemented sealed-product slice and the carriers that still prevent
full alignment:

- `crates/fret-ui/src/widget.rs` defines phase contexts and a `#[cfg(test)] TestNodeBehavior`
  interface; it contains no production behavior trait.
- `crates/fret-ui/src/tree/pointer_gesture.rs` owns the Window-scoped sealed gesture ledger, while
  `crates/fret-ui/src/tree/node_storage.rs` retains production nodes through the sealed
  `NodeKernel::Element` carrier. `Node::widget` and production dynamic behavior no longer exist; a
  `#[cfg(test)] TestBehavior` branch preserves narrow mechanism probes. Each lifecycle method uses
  an explicit exhaustive variant match, while the retention policy forbids both the deleted
  forwarding macro and wildcard arms in this owner. PointerRegion and
  Pressable dispatch access the ledger through a crate-private `EventCx` capability; the generic
  public `PointerRegionState` and private `PressablePressTracking` carriers no longer exist. The
  Pressable source boundary permits generic element state only for `PressableActionHooks`.
- `crates/fret-ui/src/declarative/host_widget.rs` retains `ElementKernelState` as three sealed
  ownership blocks for identity, local interaction state, and phase products. Its
  `host_widget/command.rs` and `host_widget/platform_text_input.rs` modules are source-gated static
  retained-kind dispatch islands. UiTree platform query, edit, and snapshot entry points consume
  the same validated frame projection, and a production-wide reference inventory binds the
  universal dispatcher and raw frame-record accessors across aliases and local re-exports. The root
  and remaining phase modules still host the universal dispatcher pending their own
  `ElementRecord`-kind routes.
- `crates/fret-ui/src/declarative/frame.rs` stores the current
  `FrameElementRecord`/`ElementInstance`
  projection in `WindowFrame.instances`.
- `tools/check_code_retention_zones.py` builds one build-local, deeply immutable production Rust
  snapshot through `tools/vnext_code_retention/source_index.py`. Drop discovery, removed-symbol,
  migrated-state, generic and universal reference inventory, boundary, forbidden-token, and module
  resolution passes consume that snapshot without later source I/O. Every selected source is read,
  lexed, and parsed exactly once per normal or strict run. Configured roots and exact paths must
  match literal directory-entry spellings, while exact snapshot membership prevents
  case-insensitive host filesystems from resolving a differently cased Rust module name.
- `crates/fret-ui/src/canvas.rs` now limits boundary publication to
  `BoundarySceneFragmentProduct`, directly produces sealed entries, and requires a complete hosted
  resource touch report before retained replay, but it still defines retained `CanvasPaintHooks`;
  declarative host prepaint/paint paths still recover those callbacks from element-local state.
- `crates/fret-ui/src/managed_surface.rs` and declarative host modules have deleted generic output
  transport, but still expose the broader managed-surface hook family that must be decomposed into
  focused protocols.
- `crates/fret-ui/src/tree/view_boundary.rs` owns the sealed indexed boundary product and dedicated
  VirtualList slot. `crates/fret-ui/src/elements/runtime.rs` still contains the two declared
  generic element-state maps and their incomplete owner coverage, but no longer owns an
  `AnyElement` vector pool or layout-query marker state. `ElementStateKey` pairs an element identity
  with a runtime-issued `LegacyGlobalId`; the view-cache boundary also indexes current-frame
  `ElementStateAccess` records by exact element/owner identity so prebuilt declarative children can
  be adopted when their concrete membership is known without restoring the deleted generic hook scan.
  Miss-fast state queries prepare the Window frame before returning a non-registration miss, so
  unrelated two-frame state still ages deterministically. Its private SelectableText, VirtualList,
  Scroll, and Scrollbar stores plus exact view-cache membership lists are the replacement pattern
  for the remaining kernel families.
  Rendered and candidate legacy-global observations retain only process-unique runtime-issued
  `LegacyGlobalId`; their `TypeId`, type metadata, and typed values remain in the runtime compatibility
  arena until U21/U23 replace that bridge with exact Resource dependencies.
- `crates/fret-ui/src/tree/dispatch/observer.rs` returns prevented default actions as a stack-local
  dispatch receipt. Layer interaction consumes `ClearFocusOnOutsidePress` directly in mouse and
  delayed-touch callers; no retained node, Window state, or generic element state stores the
  handshake.
- `ecosystem/fret-code-editor/src/editor/{state.rs,mod.rs,paint/}` provides the first production
  lowering and indexed replay consumer, including fail-closed recovery after Canvas resource
  eviction. Docking and node minimap consumers prove that generic output transport is no longer
  required by those surfaces. Docking's remaining paint-time snapshot rebuild is an explicit
  associated-frame-state acceptance gap, not the final performance architecture.
- `ecosystem/fret-ui-material3/src/foundation/indication.rs` keeps pointer-origin history in the
  recipe-owned indication runtime and attaches an explicit PointerRegion observer. This removes a
  public kernel-state dependency but still uses legacy closure hooks pending HandlerId migration.

Current tests around remaining Canvas callbacks, managed-surface phases, text editing, scrolling,
semantics, and release behavior still need conversion into parity and deletion gates. The focused
U9 regressions cover unregistered-query aging, exact current-frame cache membership, and a synthesized
cached overlay retaining a prebuilt child action hook across skipped frames. Scroll and scrollbar
state regressions also prove deterministic two-frame eviction and exact cache/retained membership
without generic access.
The sealed-boundary tests
prove this slice only; they do not justify retaining the old execution doctrine or claim full U9
alignment.

## References

- ADR 0141: `docs/adr/0141-declarative-canvas-element-and-painter.md`
- ADR 0327: `docs/adr/0327-frame-pipeline-v2-and-view-boundaries.md`
- ADR 0334: `docs/adr/0334-public-authoring-and-element-lowering-v2.md`
- ADR 0336: `docs/adr/0336-owned-runtime-code-and-code-free-retention.md`
- ADR 0341: `docs/adr/0341-capability-scoped-ui-handler-contexts.md`
- Zed/GPUI Element contract: `repo-ref/zed/crates/gpui/src/element.rs`
- Zed/GPUI Canvas: `repo-ref/zed/crates/gpui/src/elements/canvas.rs`
