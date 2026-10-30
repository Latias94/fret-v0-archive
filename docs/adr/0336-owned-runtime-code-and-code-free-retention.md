# ADR 0336: Owned Runtime Code and Code-Free Retention

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "partially-aligned",
  "vnext_contract_domains": [
    "code-free-retention",
    "runtime-code-ownership",
    "safe-point-census"
  ],
  "supersedes": [
    "0074",
    "0086",
    "0105",
    "0110",
    "0111",
    "0213",
    "0223",
    "0308"
  ],
  "amends": [
    "0001",
    "0005",
    "0034",
    "0141",
    "0159",
    "0176",
    "0177",
    "0178",
    "0184",
    "0224",
    "0312",
    "0327"
  ],
  "amended_by": [
    "0341",
    "0345"
  ]
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Partially aligned

Date: 2026-07-12

Last amended: 2026-10-30

Decision owner: runtime code ownership, owner/epoch carrier accounting, code-free retained zones,
origin rejection, safe points, quiescence, reverse teardown, and old-epoch census proof.

Implementation status is maintained only in
[`IMPLEMENTATION_ALIGNMENT.md`](IMPLEMENTATION_ALIGNMENT.md). Execution state belongs to the
[active plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) and
[workstream](../workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json).

## Context

Callbacks, typed erased state, futures, wakers, timers, subscriptions, queued effects, platform
completions, factories, caches, statics, TLS, and destructors can all keep user code executable.
Resetting a tree, advancing a generation, cancelling without acknowledgement, or leaking old values
does not prove that this code has stopped or that its drop glue has run.

The same proof is required for ordinary Window/Workspace teardown, Extension replacement, and
structural live-code patching. This ADR defines the engine-independent ownership, safe-point,
quiescence, teardown, and census primitives consumed by ADRs 0335 and 0337.

## Decision

### Incremental proof maintenance

ADR [0345](0345-incremental-window-products-and-scene-execution.md) permits versioned validation established at sealed construction and audited mutation boundaries.
The ownership, exhaustive field classification, runtime incomplete-state downgrade, exact generations, Extension-departure, and destructive safe-point census requirements below remain mandatory even when in-process patching is deferred.
Replacing a per-phase inventory scan requires equivalent mutation coverage and adversarial tests; disabling scans or trusting an unversioned flag is not an implementation of this amendment.


### Register every code carrier before publication

A value is code-bearing when it may contain or depend on patch-domain code, including a function
pointer, closure, trait-object vtable, future, waker, callback, typed Rust layout, destructor,
static/TLS value, raw pointer, cross-epoch `TypeId`, erased value, or any unproven carrier.

Registration occurs before external reachability and records:

```text
CarrierId
closed CodeCarrierKind
generational OwnerId
monotonic CodeEpoch
lifecycle state
parent/scope and diagnostic origin
```

Unregistration occurs only after destruction completes successfully. A drop panic leaves the
carrier counted, poisons the owner/epoch, and blocks zero proof. An inactive Window handler is
counted before publication but cannot execute until current publication membership permits it.

A sibling-owned Window UI product carries one non-cloneable retention receipt. Replacement commit
issues one non-cloneable retirement request bound to the runtime, Window, retired publication, and
the unique replacement publication used as its swap nonce. Only complete external-product
destruction and successful carrier unregistration may turn that request into a retirement proof.
The committed swap accepts only the exact proof, retires the old runtime products, and then yields a
separate source-activation capability. Missing, mismatched, or unaccepted proof poisons admission and
leaves a named census blocker; it never authenticates old-epoch zero.

`Application` and the sibling Window UI authority share one strong lifetime anchor to the same
runtime accounting state. A `WindowUiRuntime` releases that anchor only after its external products
have been destroyed through panic-isolated cleanup and their successful receipts have unregistered.
Dropping `Application` first therefore cannot turn product cleanup into a weak-upgrade leak. Failed
receipt cleanup remains counted and fail-closed.

The runtime indexes each outstanding external product by its exact Window publication. Every receipt
registers a root carrier for the product lifetime. An audited attribution inventory additionally
registers one carrier for each exact Extension root generation retained by that product. Registration
validates every claimed origin, walks it to the nearest live Extension ancestor, and verifies the
Extension ledger mapping before any receipt or index record becomes visible. Duplicate descendant
origins normalize to one Extension-root generation.

Publication preparation derives the initial inventory from every runtime relationship retained by
the candidate: placement-owning and observed Entities, resolved Resource provider slots, published
Handler bindings, and Subscription source activators. The resulting move-only inventory is bound to
the exact runtime, Window scope, and publication ID; registration against another coordinate fails
before any product receipt or carrier becomes visible.

An inventory is explicitly complete or incomplete. Complete means every callback, vtable, drop path,
provider-derived typed value, static pointer, and other code-bearing field has been classified;
declaring completion without that exhaustive proof violates the sibling integration contract. Any
complete proof is non-cloneable and must be consumed once by the exact prepared publication and
sibling product it audited; a proof for one product cannot authorize another through a safe API. Any
incomplete product conservatively blocks every Extension departure. A complete product blocks only
the departing Extension generations it names, so a disjoint product is not a departure blocker. In
the V1 baseline an exact intersecting product causes runtime `RestartRequired` before owner close;
the public lifecycle maps that disposition to `RecoveryRequired`. Only ADR 0337's later conditional
all-Window coordinator may retire and acknowledge every intersecting
product and then authorize the destructive boundary. Carrier unregister and index removal are one
panic-isolated accounting boundary: failure poisons admission and cannot expose owner zero. The
index is admission evidence, not by itself an owner-zero proof.

The production UI owner may mark the runtime-derived inventory complete only through a
compiler-exhaustive outer-field classification of the detached sibling product, including the
publication, retained tree and node products, Window frame, every element-instance variant, and
Window element state. Adding a retained field without classifying its code/drop provenance must fail
compilation. A sealed default product may publish a complete inventory only after that proof.
Products containing behavior trait objects, unclassified typed state, application-wide observation
or model-backed bindings, static code pointers, or author callsite pointers remain explicitly
incomplete and block every Extension departure.

Portable text DTOs must not retain an unclassified external image address through a short-string
optimization. Font feature and variation-axis labels use the owned core `TextFontTag` value at
their public construction/deserialization boundary. Its private storage can be inline or owned
heap data; accepting an input backed by a static string must copy its contents. Ordinary Clone
then preserves ownership for Theme tokens, base/refined styles and attributed spans alike.
Runtime provider authority does not prove the provenance of nested allocations. Do not add
per-consumer string copying or special-case a Theme as safe while raw text styles retain the
same unproven pointer. This ownership rule preserves the existing string wire format and
best-effort tag interpretation; it does not establish font/backend resource lifetime or prove
complete retained-UI departure.

Compiling diagnostics support is not itself retained provenance and must not change lifecycle,
replacement, or reconstruction eligibility. An empty diagnostics store, or a store containing only
sealed code-free IDs and owned kernel data, is classified exactly the same in diagnostics and
non-diagnostics builds. Once a retained product records an author callsite pointer or another
unowned diagnostic field, its inventory remains explicitly incomplete until that product is
destroyed or the field is replaced by an owned/interned code-free representation. CI must exercise
both feature profiles and prove identical lifecycle outcomes for products that retained no such
record.

ADR 0337's conditional structural coordinator may consume one move-only, runtime-bound pre-close
authority for an exact retained-UI intersection. That authority is bound to the runtime, transaction,
graph revision, departing owner generations, and complete affected/preserved/absent Window set. It
cannot be cloned, reconstructed from IDs, or produced by ordinary author or host code. The current
cross-crate regression route is an explicit `#[doc(hidden)] unsafe` owner-crate test seam. It remains
compiled, but is unsupported and excluded from the ordinary facade, teaching surface, supported safe
V1 contract, and release-enablement evidence; it is not a general capability boundary. The V1 ordinary path
does not issue it and instead returns runtime `RestartRequired` before `Closing`.

When enabled, the coordinator must keep every old head coherent through reversible preflight, then
close ordinary admission and destroy every affected code-bearing product under owner/epoch accounting
before owner close or CodeEpoch advancement. Only code-free descriptors may cross that boundary.
Fresh products, handlers, sources, placements, and typed state are constructed under the new owner or
epoch; batch publication, presentation, final liveness validation, and commit complete before
dispatch reopens. Partial cleanup continues fail-closed, the first precise fault remains sticky, and
no post-`Closing` edge resumes old user code or claims rollback.

The participant, receipts, pins, cleanup barriers, and any sibling UI attestation remain sealed
owner-crate integration types. Their concrete states and implementation progress belong in the active
workstream. The doc-hidden unsafe seam used by cross-crate regression tests does not widen the public
authoring vocabulary, substitute for old-epoch-zero, or make the conditional capability available to
ordinary safe production code.

### Owner, placement owner, epoch, and origin

`OwnerId` is kernel-allocated and generational. Runtime, Extension, Entity, Resource scope, and
other lifecycle owners use it; stale generations never alias a reused slot.

Every dynamically allocated Entity also records one code-free lifetime-domain owner: the
Application root or an exact active Extension-session root. Before allocation, the runtime resolves
both the target Entity owner and the currently executing handler/work origin owner through owner
ancestry to their lifetime-domain roots. It selects the most restrictive domain when one is an
ancestor of the other and rejects allocation when the two domains are unrelated; nested updates
cannot widen authority to the Application root. The new Entity is a direct child of that resolved
domain, not of the invoking Entity, so a strong handle may outlive its creator while domain close
still fences and destroys every attributed Entity before owner zero. Extension code updating an
App-domain Entity therefore creates Extension-domain state, and code from one Extension cannot
silently allocate into another Extension's lifetime.

Each mounted View placement has one internal child owner beneath its Entity owner. It survives
republication of the same placement and closes on candidate abort, omission/retirement, Window
close, or parent Entity close. Overlapping close requests merge and preserve the earliest deadline.

`CodeEpoch` is process-local, monotonic, and never reused; overflow requires restart.
`CodeOrigin { owner, epoch }` accompanies every invocation, queue item, timer, effect, task result,
source event, and platform completion that could enter typed/user dispatch. Ingress validates both
coordinates before interpreting the payload. Closed-owner and stale-epoch work fails closed.

Window interaction membership and code execution origin are orthogonal. `WindowRoot` means that a
handler is reachable through the current Window publication and routes to the Window-level control
protocol; it does not imply that the handler's code belongs to the runtime root. An ordinary root
`RenderOnce` intake may use the runtime-root origin only when that intake explicitly carries
runtime-root authorship. A stateless component nested in a `View` must derive its handler carrier and
invocation origin from the exact live `ViewRenderAttempt` and its owning Entity generation.
Preparation revalidates the attempt, publication, Window, Entity, and derived origin before the
handler becomes reachable. Any future Extension-owned root intake must provide an equivalent
runtime-issued author-origin capability; silently falling back to the runtime root is invalid.

### Closed carrier taxonomy

Every carrier belongs to exactly one audited category:

1. active user-code execution;
2. frame-local Elements, render products, and temporary closures;
3. code registries for handlers, factories, and migration functions;
4. typed state such as Entities and Resources;
5. Tasks, Subscriptions, futures, wakers, timers, and worker jobs;
6. external OS/browser/third-party registrations;
7. origin-bearing queues and completions;
8. sealed code-free retained products;
9. audited runtime-permanent kernel carriers.

Unknown categories block closure and old-epoch zero. Runtime-permanent work may cross epochs only
when its future, state, output, vtable, allocator, and drop path are stable-kernel-owned and contain
no user code.

### Code-free is sealed and recursive

A retained product is code-free only when every field recursively consists of primitive data,
stable generational kernel IDs, sealed kernel geometry/input/semantics/scene values, versioned
bytes or DTOs, and collections whose ownership/drop path belongs to the stable kernel.

It cannot contain callbacks, trait objects, patch-domain generic containers, typed `Any`, futures,
raw user pointers, user allocators, or user destructors. Downstream code cannot implement an
`unsafe CodeFree` marker. The kernel proves the property through sealed types, explicit lowering,
and exhaustive audited schemas.

An in-process Window attachment coordinate may retain exact generational `ScopeId` values, stable
scope keys, and a monotonic Resource-resolution stamp because all fields are stable-kernel data. It
must not be serialized or reused as restart state. Native restart and web reload reconstruct
attachments through the separate stable-key `ResourceSnapshotScope` contract; converting an exact
live coordinate into a replayable cross-process capability is forbidden.

### Registries hold code; retained products hold IDs

Executable handlers, callbacks, factories, and migrations live in owner/epoch registries. UI
trees, dispatch/focus/hit-test products, caches, semantics, scene products, queues, and diagnostics
retain only code-free data and generational IDs. Topology-dependent products are reachable only
through ADR 0344's current `WindowPublicationId`.

A Resource migration codec is one transferable value-plus-lease carrier, never a raw function
pointer paired with an independently droppable carrier ID. Its code-free route descriptor may be
copied into the Extension graph, but the encoder/decoder closure remains in the exact owner/epoch
registry. Incoming codecs register under the opening owner before a transaction may wait; clean
pre-close rejection unregisters without running the owner reaper and returns the intact codec;
commit moves the same carrier into the registry. Registry removal participates in owner preflight,
scope teardown, uninstall, and shutdown. Destruction order within one owner batch is handlers,
typed Resource values, then migration codecs, followed by one final owner-reap attempt only after
every carrier released cleanly.

Migration encoder and decoder calls run under the exact generation's counted `ActiveExecution`
lease. Cleanup unregisters that outer lease without reaping, preserves the first callback,
destructor, or accounting fault, and performs no nested owner reap while user drop glue is active.
Before an opening decoder returns, its typed result replaces the staged default inside the already
counted opening-owner `TypedState` carrier; the displaced default is destroyed inside the same
execution boundary. A decoder rejection records its code-free migration error in restart evidence.
After destructive close, partial decode failure destroys every opening value and codec as one
deferred-reaper batch and never converts runtime-created state back into a caller-owned Extension.

Handler resolution validates owner, registry generation, epoch, category, typed signature, target,
scope, and current publication membership before constructing a frame-local invocation. Stale or
mismatched IDs never fall back to embedded callbacks or subtree searches. Typed action payloads
are synchronous invocation carriers and are destroyed before return; no pending `Any` plus TTL lane
exists.

Current-head layout, paint, dispatch, accessibility, semantics, command-snapshot, and platform
text-input execution resolves only through the current Window publication head and its
stack-borrowed product phase. Region hooks and bound TextInput/TextArea model-sync cleanup use that
product's exact element and timer state; a stale product cannot fall back to the legacy
`ElementRuntime`. Stateless Window-root handlers receive only a stack-borrowed action-state port
from the admitting phase. The port carries sealed code-free mutations and cannot retain or recover
`Application` as publication authority. A panic records the exact Window, publication, and
execution phase before resuming the primary payload.

The UI paint phase writes only into the caller-owned `Scene` for the admitted product. Renderer
submission, surface acquisition, and presentation remain host/render work owned by ADR 0338 and the
U12/U13/U19 units; they must consume only the scene produced for the admitted frame and may not
invent another UI head. This distinction closes current-head UI paint authority without claiming
that target-host presentation is implemented.

### Frame-local code has an explicit lease

Advanced Elements, `RenderOnce` carriers, render attempts, associated phase state, and other
patch-domain frame values hold owner/epoch `CodeLease`s. An attempt also pins every Entity it reads
until commit or discard. Before a safe point, the runtime finishes or aborts complete Window/frame
work, drops every frame carrier, clears arenas, and proves the frame-local count is zero.

Runtime integration pairs each value and lease in one `FrameCodeCarrier<T>`, consumed atomically;
sibling UI code cannot substitute another payload or `Application`, or unregister a coincident
generational slot in another runtime. The carrier deliberately does not strongly retain the whole
`RuntimeInner`: a public `'static` carrier could otherwise form a retained runtime cycle and move
full runtime shutdown into an arbitrary carrier drop. While the runtime is live, value destruction,
carrier unregister, and owner reaping are separate panic-isolated phases with mode-neutral recovery.
After the runtime has terminated, completion is a terminal fallback: it isolates value destruction
and unregisters only the original standalone ledger after successful destruction. A
value-destructor panic keeps that carrier registered rather than claiming false zero.

Every live-runtime value teardown that catches a destructor panic must end its temporary
`ActiveExecution` lease through an explicit no-reap unregister. Its result distinguishes clean
release, value-destructor panic, carrier-accounting fault, and a later owner-reaper panic. Batch and
compound teardown defer owner reaping until every sibling cleanup succeeds; a single-value boundary
may reap only after both its execution lease and value carrier unregister successfully. A normal
`CodeLease` destructor never starts owner reaping during Rust unwind. These rules preserve the first
panic payload, keep failed value carriers counted, and prevent a secondary or unrelated owner close
from being attributed to the carrier that merely triggered the reaper.

A pending handler, source activator, or other frame declaration must own its value and accounting
lease as one transferable carrier, or remain lifetime-borrowed from the runtime authority that
created it. A final implementation cannot store a weak runtime, raw `CarrierId`, and user value as
three independently droppable fields: that shape permits user drop glue to outlive the owner arena,
restart gate, and census authority.

An inert Extension Resource value remains caller-owned until transaction admission has reserved and
validated its opening owner. Before the close guard can span a driver turn, admission pairs that
erased value with one `TypedState` lease for the exact opening owner and epoch. The move-only pair
stays intact across `Poll::Pending`; successful commit transfers the same registration into the
`ResourceStore` rather than replacing it with a later registration. A reversible pre-close rejection
unregisters without owner reaping and returns the same still-live value to caller ownership. Any
accounting uncertainty poisons the exact opening owner and requires mode-neutral recovery instead of
claiming a clean return. Diagnostic text retained by the carrier is copied into runtime-owned
storage; it cannot borrow a static string from unloadable Extension code.

After admission, a pending Extension replace or uninstall is itself runtime-owned retained state.
The transaction ledger owns its prepared graph, opening owners and origins, sealed migration batch,
opening Resource and codec carriers, close authority, and bounded deadline. The public handle is a
generational identity with no destructor and cannot retain the runtime or independently drop user
code. Deadline expiry and runtime shutdown remove the ledger entry before destroying its opening
carriers under one runtime-wide owner-reap deferral. Expiry polls departing-owner quiescence before
the transaction abandonment fallback, preserving any exact Task, Subscription, mapping, or teardown
fault as the first recovery reason. The ledger owns a finite timeout independently of optionally
unbounded owner quiescence and normalizes an unrepresentable duration to a finite runtime default.
Native and web event loops consume the ledger's next deadline through the Application seam; a
best-effort delayed Dispatcher callback is not sufficient lifetime authority.

ADR 0342 defines the Element arena and sealed-node shape. A cache cannot hide or extend a frame
lease; if replay needs user code, the owning placement renders again.

### Tasks and Subscriptions are owner-bound

`Task` is a non-generic lifecycle handle for bounded callback-delivered work. Its result type belongs
to the future and completion callback, allowing heterogeneous handles in one owner collection. A
separately named advanced join API may be generic. `Subscription` owns a longer-lived external
registration and callback lifecycle.

Every Task or Subscription has exactly one executable `CodeOrigin` and epoch. An operation started
from an owner-bound `UpdateCx` also carries one exact target binding consisting of the target
`EntityId` and the target Entity origin. The target binding is a lifecycle fence and cancellation
index, not a second code owner: futures, callbacks, wakers, source drivers, drop glue, ingress
envelopes, active-execution leases, and restart attribution belong to the executable origin.
Target Entity admission, target-close cancellation, and stale-target diagnostics use the target
binding. Both coordinates are validated against the same runtime and epoch before registration.

Both APIs provide:

- closed admission for new callbacks;
- cancellation request;
- origin-tagged results/events;
- deterministic stale-result rejection;
- external unregister and active-callback drain;
- destruction acknowledgement for futures, callbacks, unregister drivers, and drop glue;
- bounded quiescence deadlines and structured diagnostics.

An explicit `cancel` request is always authoritative. Ordinary Task and Subscription handle Drop
also requests cancellation, but an Extension session may hold one exact runtime retention for the
same operation. In that case the public handle is observational: dropping it neither detaches work
nor defeats the session's close authority. The exact owner/session close requests cancellation and
waits for acknowledgement before releasing retention. Natural completion or unregister may release
retention without retroactively changing a completed outcome to cancelled. Runtime shutdown drains
all root sessions before removing Task/Subscription records and before the census/owner authorities
that account for their code-bearing records can disappear.

Imperative work started through `UpdateCx` is bound to the target Entity for cancellation and
admission, but preserves the `UpdateCx` execution origin for every code-bearing carrier and later
callback. It resolves Resources from App scope because a Task or Entity Subscription has no unique
Window. Registration rejects a foreign runtime, stale epoch, or incomparable target/execution
lifetime domains before publishing a future, source, or callback carrier. Closing either the
execution owner or the target Entity fences ingress and requests cancellation; the record remains
until terminal acknowledgement and both reverse indexes are removed. Completion and event routes
re-enter the target Entity with the original execution origin, so nested allocation and further
owner-bound work cannot widen to the target's owner or silently move into the Application root.
Declarative Window sources are placement-owned and keyed. Render only declares them; prepare
reserves inactive products, the Window head grants reachability, and post-commit activation installs
the external registration. Replacement makes old ingress unreachable at the head swap, then
cancels and unregisters it during retirement.

Source reuse requires equal `(placement, stable key)` identity and exact equality of the complete
code-free descriptor. A descriptor includes stable source kind/schema, executor lane, and canonical
registration configuration. A fingerprint is diagnostic only. Each `(kind, schema)` has one
canonical decoder; different payload meaning requires a different kind or schema.

Reuse does not make the newly declared activator unowned. The prepared batch retains that otherwise
unused value-plus-lease carrier until the publication commits, then transfers it into a
publication-bound runtime bucket. Post-commit activation first releases every retained reuse
activator through no-reap completion, runs one final owner reaper after the complete set is gone, and
only then starts genuinely new sources. Abandonment, retirement, and publication-code cleanup drain
the same bucket. A destructor, accounting, or final-reaper failure keeps the committed head, fences
activation, and reports restart-required; it cannot turn a pre-commit user-value Drop into apparent
publication success.

ADR 0337's conditional structural coordinator applies the same ownership rule to its complete
post-publication source batch. Every executor permit, activator, reverse-index entry, and cleanup
authority is reserved before visibility changes and bound to the exact runtime, Window publication,
source identity, origin, and driver kind. After the atomic head swap, sources activate in deterministic
order while ordinary dispatch remains closed. Partial activation first makes every started source
cancellation-reachable, removes the unstarted tail, releases all unused permits and activators, and
then runs the final owner-reap boundary. Precise carrier, destructor, or reaper faults win over a
generic reconstruction failure; committed heads are never presented as successful while source
membership is ambiguous.

Before final commit, the coordinator revalidates the complete replacement and preserved Window set,
active sources, cleanup authority, placements, owner Entities, Entity dependencies, attachments, and
presentation acknowledgements after all candidate pins and resulting user destructors have been
released under one runtime-wide deferral. No detached proof or caller-controlled interval may exist
between that validation and commit. Failure leaves ingress closed and enters U10a's mode-neutral recovery handoff;
success disarms cleanup only after the originating transaction commits and dispatch reopens.

Source failure diagnostics are bounded, omit payloads and secret configuration, and remain until
record retirement. Extension-source decoder and callback panics record distinct phases against the
exact Extension/contribution route before resuming the primary payload; diagnostic text is fixed
runtime data rather than author panic text. The failed route and active execution remain counted.
Ambiguous post-commit activation is fenced and restart-required; it is never
retried because that could duplicate external registration.

### Managed execution is a trust boundary

The runtime seals executable work into owner-bound send/local drivers before submitting it. The
managed executor cannot accept arbitrary futures or expose drain authority. Process-lifetime
dispatcher/spawner ports are supplied only while constructing `Application`; downstream code
cannot install, replace, or retrieve them later.

`Dispatcher` and the managed spawner are unsafe implementation contracts because safe Rust cannot
prove that scheduler wrappers retain no patch-domain code or that terminal acknowledgement covers
all drivers, wakers, captured values, and drop paths. Legacy raw-future adapters cannot enter vNext
runtime ownership. User work cannot detach into an unowned lifetime.

Uncancellable OS work may continue only behind a stable-kernel trampoline and eventually emit a
code-free envelope. It cannot retain old typed payloads or defer old-epoch destruction.

### Completion control cannot be lost to payload pressure

Typed Task results remain in counted Task records. Registration reserves bounded completion
admission before any carrier or driver is published. The permit follows terminal notification
through ingress, bounded dispatch, and busy-Entity deferral. Capacity exhaustion rejects Task start.

A driver reaches `CompletionPending` before notification. The public Task is terminal only after
the runtime dispatches or discards its result. Cancellation or owner close may abandon the result,
but acknowledgement still precedes typed output destruction. Losing terminal control while the
Application is live is an accounting failure and requests restart.

The notifier is only a process-lifetime scheduling hint: it may coalesce, run reentrantly, or panic
without retracting durable terminal state.

### Cancellation, quiescence, safe point, and zero are distinct

Cancellation is a request. `QuiescenceProof` exists only after entry gates close, external sources
are detached or generation-fenced, callback leases drain, all futures/unregister drivers/workers and
their drop glue acknowledge exit, and no old-origin queue item can re-enter typed dispatch.

`LiveCodeSafePoint` is runtime-private and proves only that closure may begin: dispatch depth is
zero; no Entity/Resource transaction is active; frame, renderer submission, and presentation
ownership are settled; frame carriers are gone; new user dispatch is gated; and one coordinator
owns the transition. It does not prove background quiescence or old-epoch zero.

Teardown is forward-only:

```mermaid
flowchart LR
    A[LiveCodeSafePoint] --> B[Close entry gates]
    B --> C[Cancel Tasks and Subscriptions]
    C --> D[Unregister sources and drain callbacks]
    D --> E[Destroy drivers and acknowledge exits]
    E --> F[QuiescenceProof]
    F --> G[Snapshot allowed code-free data]
    G --> H[Reverse-topology typed/code drop]
    H --> I[Carrier ledger zero]
    I --> J[OldEpochZeroProof]
```

Unregister is part of quiescence, not best-effort cleanup afterward. Teardown may be polled without
blocking the UI thread, but a lossy wake is never treated as proof. Dependents and children drop
before providers and parent owners; map iteration never decides order. Snapshot code cannot spawn,
publish side effects, reopen owners, or acquire unrelated user-code leases.

`OldEpochZeroProof` is private, single-use, and issued only after safe point and quiescence are
consumed, all old typed state/registries are dropped, every category is zero, ingress rejects the
old epoch, and no panic or unknown carrier remains. It records epoch, counts, ledger revision,
safe-point identity, and teardown transaction. New registration invalidates it.

### Stale and unknown work fails closed

Stale IDs, origins, scopes, targets, category mismatches, duplicate unregister, ledger underflow,
false zero, drop panic, or timeout produce typed diagnostics and poison the transaction. They do
not panic in ordinary routing, search for substitutes, or become success.

Mutable, destructor-bearing, or unknown patch-domain static/TLS storage is a carrier. ADR 0337's
artifact evidence decides whether it is restart-only.

### Retained-zone policy

Mounted structure, boundary/frame products, layout/hit-test indexes, focus/capture, semantics,
scene data, renderer descriptors, queues, and diagnostics must each be either sealed code-free data,
a generational registry ID, or an explicitly frame/epoch-local carrier destroyed before safe point.
Unclassified fields block migration. Identity and membership use authoritative indexes; runtime
paths do not reconstruct them by scanning cached subtrees or parent pointers.

## Supersession and Amendment

This ADR supersedes the callback storage, Model work, leak/reset safety, app-driver execution,
cache closure retention, and hook ownership decisions listed in metadata.

ADR 0341 defines the UI-specific HandlerId invocation and concrete context boundary. ADRs 0342 and
0343 refine frame carriers, retained nodes, release batches, and virtual-list products. ADR 0344
refines inactive candidate reservation, one-head reachability, and deferred retirement. None
weakens this ADR's code classification, ledger, poison, quiescence, or zero-proof ownership.

The amended ADRs retain their scheduling, mechanism, and diagnostic goals only under origin-tagged
queues, sealed retained products, owner-bound work, code-free frame products, and explicit
publication coordinates.

## Consequences

### Positive

- Extension teardown and live-code patching share one lifecycle substrate.
- Stale callbacks and late results fail closed through identities rather than pointers.
- Retained UI optimizations survive normal frames without retaining user code.
- Diagnostics identify the exact owner and carrier blocking teardown.
- Safe point, cancellation, quiescence, and zero are separately provable.

### Costs

- Every code-bearing allocation and external registration needs accounting.
- Detached executors and retained callback conveniences must be deleted.
- Code-free lowering requires explicit DTOs and registries.
- Drop panic and non-cooperative work become restart-level outcomes.
- Sealed schemas and a closed taxonomy require continual review discipline.

## Rejected Alternatives

- **Advance a dispatcher generation:** rejects some new starts but does not join running code or
  destructors.
- **Leak old values:** keeps code reachable and makes zero unprovable.
- **Trust cancellation without acknowledgement:** futures and drop glue may still execute.
- **Store closures in retained nodes behind `Arc`:** changes pointer ownership, not code lifetime.
- **Let downstream types declare themselves code-free:** permits unsound assertions about hidden
  vtables, pointers, and generic drop paths.
- **Treat empty queues as zero:** ignores active execution, typed state, workers, registries,
  external callbacks, statics, and TLS.
- **Detach work and reject only results:** the future and destructor still execute old code.

## Risks and Mitigations

| Risk | Mitigation |
| --- | --- |
| The carrier ledger misses a new storage form. | Use a closed taxonomy, fail unknown categories closed, and require retained-zone review. |
| Cancellation stalls the UI thread. | Poll teardown, use bounded deadlines, and request mode-neutral recovery on timeout. |
| Panic cleanup creates a false zero. | Unregister only after successful destruction and retain poison/blockers after panic. |
| Code-free wrappers hide user code. | Prove the property recursively with sealed concrete types; prohibit downstream markers and typed `Any`. |
| Terminal notifications are dropped under load. | Reserve bounded control admission before work starts and persist terminal state independently of wakes. |

## Required Evidence

Alignment requires reproducible evidence that:

1. Every carrier family registers before reachability and reaches zero only after successful
   destruction; unknown and panic cases block proof.
2. Owner generation, epoch, handler signature, scope, target, and publication validation reject all
   stale ingress before typed payload interpretation.
3. Retained-zone inspection finds only sealed data and generational IDs; no callbacks, vtables,
   typed `Any`, futures, user destructors, or hidden factories remain. Exact in-process attachment
   coordinates are non-serializable and cannot substitute for stable-key restart state.
4. Frame-carrier panic, candidate abort, cache replay, and normal commit all drain counted leases
   without extending them across frames.
5. Entity and placement-owned Tasks/Subscriptions prove bounded admission, cancellation,
   unregister, callback drain, terminal acknowledgement, busy-owner fairness, and late-result
   rejection. Entity-bound work additionally proves that the executable origin survives
   cross-owner `UpdateCx` registration and callback re-entry, that target-Entity close and
   execution-owner close each fence the work, and that unrelated lifetime domains reject before
   any carrier or external registration becomes reachable.
6. Completion payload pressure cannot lose terminal control or require an unbounded registry scan.
7. Safe point, quiescence, and old-epoch-zero capabilities are non-forgeable, ordered, single-use,
   and withheld for every injected timeout, stale origin, unknown carrier, underflow, or drop panic.
8. Reverse teardown is deterministic and descendant-first across Entity, placement, Resource,
   Extension, Window, Workspace, and Application closure.
9. Dynamic Entity allocation chooses the most restrictive comparable Application/Extension lifetime
   domain, rejects unrelated domains without residue, survives creator-Entity close, and cannot
   survive domain close or widen through nested updates.
