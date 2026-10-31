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

Last amended: 2026-11-01

Decision owner: advanced Element lifetime, layout/prepaint carrier state, Canvas execution,
retained node representation, static kernel dispatch, code-free resource release, and frame-carrier
failure semantics.

Implementation status is maintained only in
[`IMPLEMENTATION_ALIGNMENT.md`](IMPLEMENTATION_ALIGNMENT.md). Execution state belongs to the
[active plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) and
[workstream](../workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json).

## Context

Advanced Elements must be low-level values rebuilt through normal View lowering, while retained UI
must contain only sealed data or stable IDs. A retained `Widget` hierarchy, Canvas callback state,
catch-all managed surfaces, and `(TypeId, Box<dyn Any>)` phase products instead create a second
object runtime: caches can execute code no longer recreated by the owner, arbitrary state crosses
frames, and cleanup depends on retained vtables.

Fret adopts GPUI's associated layout/prepaint state and one-shot Canvas lifecycle, then adds explicit
owner/epoch leases, sealed retained dispatch, and code-free retirement for live-code safety.

## Decision

### Advanced Element is exclusively frame-local

An advanced `Element` exists only in the frame arena created by normal lowering. It is never stored
in a retained node, element-state map, cache, keep-alive bucket, queue, or renderer product.

Every Element and associated state is attributed to the rendering owner and `CodeEpoch` before
construction or execution and owns a `CodeLease` until destruction. The lifecycle is equivalent to:

```rust,ignore
pub trait Element: Sized + 'static {
    type LayoutState: 'static;
    type PrepaintState: 'static;
    // request_layout -> LayoutState
    // prepaint(LayoutState) -> PrepaintState + sealed products
    // paint(PrepaintState) -> sealed products
}
```

Associated state is typed frame data, not a retained downcast entry. Framework erasure inside the
active arena remains a counted carrier and cannot cross publication.

### One forward-only phase transfer

```mermaid
flowchart LR
    A[View render and normal lowering] --> B[Frame arena slot + CodeLease]
    B --> C[request_layout]
    C --> D[LayoutState]
    D --> E[prepaint]
    E --> F[PrepaintState + sealed products]
    F --> G[paint]
    G --> H[ElementRecord + release delta]
    H --> I[WindowBuildDraft]
    I --> J[Seal and destroy frame carriers]
    J --> K[Prepare inactive products]
    K --> L[One Window head swap]
    L --> M[Code-free cache replay]
```

No phase reaches backward into a state map to recover code or arbitrary typed state. A phase only
stages a declared sealed product. If cached work requires patch-domain code, the cache is stale and
the exact placement renders normally.

### Canvas is one-shot prepaint to paint

```rust,ignore
canvas(
    move |bounds, cx| -> T { /* frame-local preparation */ },
    move |bounds, state: T, painter, cx| { /* emit portable scene */ },
)
```

Both closures are `FnOnce` values owned by the frame Canvas. Prepaint produces `T`; paint consumes
`T` and its closure in the same frame. Nothing is cloned into retained state or recovered by node
identity later. A paint-only convenience uses trivial prepaint but follows the same contract.

Canvas emits normal clip, transform, opacity, effect, hit-test, scene, and code-free resource-handle
products. It exposes neither immediate GPU/platform access nor a second render path.

### Retain records and concrete kernel state

A retained node has the conceptual shape:

```rust,ignore
struct Node {
    record: ElementRecord,
    local: KernelLocalState,
    handlers: KernelHandlerBindings,
    children: KernelChildren,
}
```

- `ElementRecord` is a sealed exhaustive description of node kind, style, semantics, resources,
  identity, and portable phase products.
- `KernelLocalState` is a concrete kernel-owned family for scrolling, text editing, focus,
  selection, virtualization, and other built-in mechanism state.
- handler bindings contain only `HandlerId` and sealed route/kind/signature metadata reachable
  through the node's current Window publication.
- topology and indexes use stable IDs and code-free values.

Retained graphs contain no Widget behavior object, downstream node vtable, callback, typed `Any`,
user-defined destructor, or general hook bag. Public `Element` is not a retained-node interface.

### Controlled text separates editing data from resource custody

The built-in single-line editor separates a private owned editing record from renderer and host
resource custody. That record contains the committed working String and revision, directed
UTF-8 caret/anchor, preedit bytes/cursor/replacement range, and same-tick IME deduplication data.
It may be cloned to prepare an edit without cloning a resource-owning kernel. It contains no
text blob, timer, clipboard token, route, callback, user destructor or Model. Existing grapheme,
UTF-8/UTF-16 and composition helpers remain the editing algorithm; this representation is not a
second editor implementation.

Resources, geometry, timers and completion tokens remain uniquely owned by the concrete editor
kernel and are separately invalidated, transferred or retired. A derived Clone or an exhaustive
data-field audit alone grants no publication/epoch or resource-transfer authority. Controlled
record admission must distinguish its owned value and sealed handler binding from the frozen
legacy Model source; the latter remains ineligible rather than receiving a blanket code-free
classification. Every new receiving and lifecycle slot participates in the existing exhaustive
kernel dispatch and retained-field inventory.

An ordinary continuation uses ADR 0344's exact kernel custody plan, including pending timer and
clipboard delivery. It does not reconstruct an unchanged editor and label copied state as
physical reuse. Structural reconstruction retains no editor/preedit payload through this path;
draft/checkpoint policy remains with Entity/Resource and ADR 0337.

### Exhaustive static dispatch

Layout, replay, paint, events, semantics, command availability, and teardown dispatch through
exhaustive matches over sealed kernel kinds. Focused modules and direct hot paths are allowed, but
no object-safe lifecycle supertrait is retained.

`Widget`, universal host dispatchers, catch-all managed-surface props/hooks/contexts, and retained
Canvas hooks are deleted. A new retained mechanism requires an explicit code-free schema and
exhaustive lifecycle implementation.

### Extensibility remains frame code plus data

Downstream Elements may execute typed frame-local layout/prepaint/paint code, compose ordinary
elements, emit supported sealed products, bind `HandlerId`s, and use typed ExtensionPoints whose
retained contributions are code-free.

They may not install a retained node vtable, arbitrary lifecycle hook, callback-bearing custom
node, or erased private state. Most custom drawing stays downstream; only new retained authority
requires a kernel protocol review.

### Replace catch-all surfaces with focused protocols

| Need | Contract |
| --- | --- |
| Custom scene emission | Frame-local Canvas/advanced Element |
| Viewport or GPU embedding | Named viewport data plus target-host resource IDs |
| Prepaint geometry/product | Sealed typed kernel product variant |
| Event or command behavior | HandlerId plus ADR 0341 context |
| Hit testing | Sealed shape/mask data |
| Resource lifetime | Code-free ownership plus `KernelReleaseBatch` |
| Domain policy | View/Entity or ecosystem component |

There is no generic typed output store or context combining layout, paint, event, command, and
resource authority.

### Seal frame and boundary products

Every retained phase product is a closed enum variant or dedicated concrete slot, never
`(TypeId, Box<dyn Any>)`. Its schema declares owner, Window publication and placement/frame/revision
coordinates, replay/replace policy, recursive resource closure, invalidation, and teardown.

Boundary scene fragments use one sealed indexed product with declared capacity and code-free
entries. Construction rejects duplicate IDs, empty chunks, and inconsistent planned counts. Replay
performs exact ID lookup and touches only each chunk's declared resource closure. Failed replacement
explicitly clears that concrete product so an older same-key value cannot reappear.

Canvas prepaint returns sealed entries directly. Virtual-list prepaint remains a distinct concrete
slot because its membership protocol is different. Boundary-local fragments are not proof of a
complete Window scene and cannot be published as an authoritative Window manifest. Until a complete
Window-level chunk producer exists, ordinary UI uses the complete compatibility scene path; this
preserves pixel correctness without claiming chunk-native performance.

### Release resources through code-free batches

Retained resource ownership is sealed handles and counts. Node replacement, removal, cache/keepalive
eviction, candidate abort, publication retirement, and Window teardown produce a generation-tagged
`KernelReleaseBatch` consumed exactly once by the owning service.

Release never reconstructs an Element, invokes user code, scans scene operations, or consults typed
state. Commit publishes acquisition ownership but executes no release. Duplicate, unknown, or
underflow operations poison teardown and block census zero.

### Cache hits execute no patch-domain code

A cache hit may validate code-free keys/revisions, replay sealed products, touch declared resources,
and update code-free diagnostics. It executes no callback, factory, destructor, trait-object method,
or erased adapter. This is recursive across the full product graph.

### Failure, panic, and teardown

All frame work stages in ADR 0344's detached Window candidate. If construction, lowering, layout,
prepaint, or paint fails/panics:

1. no topology, product, handler/dependency, cache, membership, or attempt state publishes;
2. staged acquisitions become aborted-candidate retirement work;
3. each remaining arena slot drains under an independent unwind boundary;
4. the previous complete Window publication remains current;
5. diagnostics identify placement, owner, epoch, phase, and carrier.

A carrier-drop panic leaves its ledger blocker, poisons teardown, and prevents safe-point or
old-epoch-zero proof. Other slots and release batches still receive isolated cleanup attempts.

Commit only swaps the head and queues the old publication. It runs no release or user destructor.
Normal teardown closes new frame admission, settles active Window transactions, retires publication
products outside the commit gate, drains arenas, applies code-free release, then requests census
proof. Removing a placement does not destroy its Entity; dropping the Entity invalidates all
placements. Retained-node drop never runs downstream code.

### Singular ownership

- `fret-runtime`: owner/epoch leases, census, poison, registry IDs, and safe-point proofs.
- `fret-ui`: frame arena, Element lifecycle, sealed schemas, static dispatch, detached Window build,
  inactive preparation, and release-batch production.
- `fret-core`: portable code-free geometry, input, semantics, scene, and resource IDs.
- renderers/hosts: consume sealed products and release batches without executing Element code.
- ecosystem: authors Views, components, frame-local Elements, and policy; no retained lifecycle
  implementations.

## Relationship to Other ADRs

ADR 0334 remains the public authoring/lowering owner; ADR 0336 owns code classification and census;
ADR 0341 owns handler invocation; ADR 0327 owns named phases/boundaries; ADR 0141 retains Canvas
goals; ADR 0343 applies this model to virtualization; ADR 0344 makes every product a facet of one
Window candidate and owns publication/retirement.

## GPUI Comparison

Fret adopts GPUI's frame-local Element, associated phase state, and one-shot Canvas. It adds counted
owner/epoch leases, sealed retained dispatch, publication-gated handlers, recursive code-free
caches, and census-aware panic/resource teardown.

## Consequences

### Positive

- One retained runtime replaces nested declarative and behavior-object runtimes.
- Cache hits cannot execute old code.
- Exhaustive schemas make new kernel authority visible.
- Canvas/custom drawing remains expressive without a universal hook object.
- Resource release is deterministic and independent of retained behavior.
- Associated types replace runtime phase-state downcasts.

### Costs

- Widget, universal dispatcher, managed surfaces, and retained Canvas hooks require coordinated
  deletion.
- Built-in text, scrolling, viewport, semantics, and command paths need concrete dispatch.
- Frame-arena unwind accounting and resource staging add kernel complexity.
- New retained capabilities require framework schema work.

## Non-Goals

- Component or domain-specific Canvas policy.
- Renderer/platform access from ordinary Views.
- Source compatibility with retained behavior APIs.
- Arbitrary third-party retained node behavior.
- Freezing private enum names before implementation.

## Rejected Alternatives

- **Keep Widget privately:** private vtables still retain code and couple cache/cleanup to behavior.
- **Narrow a universal managed surface:** the hook bag remains a second runtime and grows exceptions.
- **Store phase state in typed `Any`:** hides ownership/lifetime errors and permits cross-frame code.
- **Retain epoch-tagged Canvas closures:** still pins old code and executes outside owning render.
- **Allow downstream node behavior traits:** defeats exhaustive teardown and code-free proof.
- **Release resources from user-visible Drop:** makes release depend on retained Rust behavior.

## Risks and Mitigations

| Risk | Mitigation |
| --- | --- |
| Static dispatch becomes monolithic. | Split phase modules over one exhaustive node kind and track variant coverage/size. |
| Extensibility feels closed. | Keep frame-local Element public and add typed data protocols only for demonstrated retained needs. |
| Staging increases allocation. | Use reusable typed arenas and gate allocation plus p95 phase time. |
| A custom element needs durable state. | Put user state in Entity/Resource and retain only sealed kernel state and HandlerIds. |
| Cleanup panics or double-releases. | Isolate slots, use generation-tagged exactly-once batches, retain poison, and require restart. |

## Required Evidence

Alignment requires reproducible evidence that:

1. Retained-zone checks find no Widget/managed-surface behavior, Canvas callbacks, typed `Any`,
   arbitrary product outputs, or user destructors.
2. Every advanced Element and associated state is counted before execution, destroyed by seal/abort,
   and absent at safe point, including injected panics in every phase/drop position.
3. Canvas transfers one typed prepaint value into one paint call and never persists either closure.
4. Exhaustive kernel dispatch covers every retained kind and cache hits execute zero patch-domain
   code.
5. Boundary products reject invalid construction, replay by exact identity, clear stale same-key
   values on failure, and never claim complete Window scene coverage.
6. Resource acquisitions/releases are balanced exactly once across commit, abort, cache eviction,
   subtree removal, keep-alive eviction, retirement, and Window close.
7. Failure injection preserves the exact old Window head while draining candidate products and
   retaining a blocker for any unproven destruction.
8. External advanced Elements can compose and draw through frame-local code plus sealed products
   without defining retained lifecycle behavior.
