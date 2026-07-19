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

The first U9 carrier conversion is implemented: text-input insertion filters are now the closed
`TextInputFilterSpec` descriptor in both declarative props and retained `TextInput` state. The
former `TextInputInsertFilter` and IMUI `InputTextCustomFilter` callback surfaces are deleted, and
normal text, clipboard, primary-selection, IME commit, and platform UTF-16 replacement paths share
the same value transform. `tools/check_code_retention_zones.py` binds five retained owners to exact
field inventories, recursively classifies ten selected fields, and reports eight erased-state field
debts plus four incomplete-owner coverage debts. This justifies partial alignment only; retained
`Widget`, `ElementHostWidget`, Canvas hooks, ManagedSurface, typed boundary outputs, and
element-local `Any` state still keep the target static-dispatch architecture open.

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

## Current Evidence Requiring Replacement

The following paths are migration evidence, not alignment with this ADR:

- `crates/fret-ui/src/widget.rs` defines the retained `Widget` lifecycle surface.
- `crates/fret-ui/src/declarative/host_widget.rs` implements the universal dispatcher and
  `Widget::cleanup_resources`.
- `crates/fret-ui/src/declarative/frame.rs` stores the current `ElementRecord`/`ElementInstance`
  projection in `WindowFrame.instances`.
- `crates/fret-ui/src/canvas.rs` defines `CanvasPaintHooks`; declarative host prepaint/paint paths
  recover those closures from element-local state.
- `crates/fret-ui/src/managed_surface.rs` and declarative host modules expose the general-purpose
  managed-surface hook family.
- `crates/fret-ui/src/tree/view_boundary.rs` and related prepaint product paths use erased typed
  output storage that must converge on sealed product variants.

Current tests around Canvas resources, managed-surface phases, text editing, scrolling, semantics,
and boundary products should be converted into parity and deletion gates; their existence does not
justify retaining the old execution doctrine.

## References

- ADR 0141: `docs/adr/0141-declarative-canvas-element-and-painter.md`
- ADR 0327: `docs/adr/0327-frame-pipeline-v2-and-view-boundaries.md`
- ADR 0334: `docs/adr/0334-public-authoring-and-element-lowering-v2.md`
- ADR 0336: `docs/adr/0336-owned-runtime-code-and-code-free-retention.md`
- ADR 0341: `docs/adr/0341-capability-scoped-ui-handler-contexts.md`
- Zed/GPUI Element contract: `repo-ref/zed/crates/gpui/src/element.rs`
- Zed/GPUI Canvas: `repo-ref/zed/crates/gpui/src/elements/canvas.rs`
