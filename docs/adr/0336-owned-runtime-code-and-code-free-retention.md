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
    "0341"
  ]
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Partially aligned

Date: 2026-07-12

Last amended: 2026-07-28

Decision owner: runtime code ownership, owner/epoch carrier accounting, code-free retained zones,
origin rejection, safe points, quiescence, reverse teardown, and old-epoch census proof.

## Context

Fret's current runtime can retain user code in many forms:

- callbacks and action hooks inside mounted elements or retained state;
- typed Models and Globals stored through `Any`;
- futures, executor jobs, timers, subscriptions, and detached work;
- queued effects, inbox messages, and platform completions;
- Plugin factories and service registry trait objects;
- cache roots and frame products that may retain render closures;
- thread-local or static storage in patch-domain code.

The current Subsecond path receives a websocket notification on a worker thread and may call
`subsecond::apply_patch` before the main event loop resets the UI. The reset path can use
`mem::forget` to avoid dropping the old tree, and dispatcher generations prevent some old work from
starting but do not prove that already-running futures, closures, vtables, typed values, or their
drop glue have stopped executing.

Leaking old values is not quiescence. Cancelling a future is not proof that its code and destructor
have finished. Clearing one tree is not proof that all old code is unreachable.

The same ownership problem exists without live code: Extension uninstall, Window/Workspace teardown,
and replacement need to close entry gates, stop work, reject late results, and prove that an owner no
longer has runtime residue.

This ADR defines the engine-independent lifecycle primitives. ADR 0335 consumes them for Extension
transactions. ADR 0337 consumes them for live-code transactions. Neither may redefine or weaken the
safe-point or census contract.

## Decision

### 1. Classify every value that can carry user code

Every runtime value that can execute, reference, or drop patch-domain code is a registered code
carrier before it becomes externally reachable.

Code-bearing includes more than closures. A value is code-bearing when it may contain or depend on:

- a patch-domain function pointer or closure;
- a trait-object or other patch-domain vtable;
- a future, waker, callback, factory, or event handler;
- a typed Rust value whose layout or methods come from patch-domain code;
- patch-domain drop glue, including monomorphized generic destruction;
- a static or thread-local value with mutable state or a destructor;
- a raw pointer or reference into patch-domain storage;
- a `TypeId` or type-erased value used beyond the active epoch;
- any unknown carrier whose code-free status cannot be proven.

Registration records:

```text
CarrierId
CodeCarrierKind
OwnerId
CodeEpoch
lifecycle state
creation site/category diagnostics
parent owner or scope, when applicable
```

Registration happens before publication. For Window UI handlers, registry reservation and
publication reachability are separate phases: a counted inactive handler cannot run until it belongs
to the current `WindowPublicationId`. Unregistration happens only after the value is truly dropped
and its drop implementation returns successfully. A drop panic leaves the carrier recorded and
poisons the owner/epoch; it does not decrement the census optimistically.

### 2. Use generational `OwnerId` and monotonic `CodeEpoch`

`OwnerId` is a kernel-allocated generational identity for runtime, Extension, Entity/View, scope,
and other lifecycle owners. An ID slot cannot be silently reused while a stale reference exists.

Every live View placement has an internal `ViewPlacement` child owner under its Entity owner. The
child survives ordinary same-placement Window republication, but a new candidate-owned placement
abort, placement retirement, Window close, or ancestor Entity close fences it and enters the
normal quiescence engine. Overlapping parent/child close requests merge and preserve the earliest
quiescence deadline. This gives placement-local work one actual owner rather than a second
attachment-only lifetime. The Window publication keeps code-free membership coordinates; it does
not become an alternative owner registry.

`CodeEpoch` is a process-local, monotonically increasing code generation. It never wraps or reuses a
value in one process. Overflow is restart-required.

`CodeOrigin { owner, epoch }` is attached to every handler invocation, queue entry, timer, effect,
task result, inbox message, platform completion, and external callback that can cause user code to
run or a typed value to enter the runtime.

Ingress validates both owner generation and epoch. Work from a closed owner or stale epoch fails
closed before payload interpretation or user dispatch. Rejection remains required when the
underlying OS operation could not be cancelled.

### 3. Define a closed carrier taxonomy

The runtime recognizes these carrier families:

1. **Active execution** - handler calls, update closures, render calls, drop calls, and dispatch
   stack frames currently executing user code.
2. **Frame-local carriers** - advanced Elements, RenderOnce carriers, view render products before
   code-free lowering, temporary closures, and frame-arena values.
3. **Code registries** - generational handlers, factories, action callbacks, migration functions,
   and Extension descriptors that reference executable code.
4. **Typed state** - Entities, typed Resources, Extension state, and other epoch-local Rust values.
5. **Async work** - Tasks, Subscriptions, futures, wakers, timers, worker jobs, and cancellation/drop
   continuations.
6. **External registrations** - OS/browser callbacks, file watchers, sockets, accessibility action
   callbacks, and third-party library registrations.
7. **Origin-bearing queues** - inbox entries, task results, effects, timer events, platform
   completions, and wake-triggered work.
8. **Code-free retained products** - sealed kernel data and stable generational IDs that may survive
   normal frames but never contain user code.
9. **Runtime-permanent kernel carriers** - audited framework work that may span epochs only when it
   contains no user closure, future, typed value, vtable, or drop glue.

Unknown categories are unsafe. They block owner closure and old-epoch zero rather than being counted
as code-free by default.

### 4. Seal the meaning of code-free

A retained product is code-free only when all of its fields recursively consist of:

- primitive data;
- stable, generational kernel IDs;
- geometry, input, semantics, scene, and other sealed kernel-owned values;
- explicitly versioned byte buffers or code-free DTOs;
- collections whose element and allocator/drop path are owned by the stable kernel rather than the
  patch domain.

There is no downstream-implementable `unsafe CodeFree` marker. The runtime uses sealed types,
explicit lowering, or an audited allowlist so downstream code cannot assert that an arbitrary trait
object or generic value is safe.

A code-free product cannot contain a Rust callback, trait object, patch-domain generic container,
typed `Any`, future, raw user pointer, patch-domain allocator ownership, or destructor-bearing user
value. It refers to executable behavior only through generational registry IDs.

### 5. Separate code registries from retained products

Handlers, callbacks, factories, and migration functions live in owner/epoch code registries. The UI
tree, focus/dispatch snapshots, hit-test products, layout/prepaint/paint caches, semantics products,
scene chunks, queues, and diagnostics retain only code-free data plus stable registry IDs. Every
topology-dependent Window product is also tagged with and activated by the single publication head
defined in ADR 0344; storage ownership does not create an independent current truth.

For UI dispatch, every retained element, mounted hook table, and tree product stores only a
`HandlerId` plus sealed code-free route, kind, signature, and target metadata. Callback code remains
in the owner/epoch registry. A concrete UI handler context exists only on the validated invocation
stack defined by ADR 0341; it is never a retained field or queue payload.

Resolving an ID checks:

- owner generation is active;
- registry slot generation matches;
- code epoch is current;
- the requested handler/factory category matches;
- the UI handler kind and typed invocation signature match;
- the target scope/window/entity is still valid;
- a Window-bound handler belongs to the current Window publication's immutable membership.

Any mismatch fails closed and records structured diagnostics. It never falls back to an old callback
or searches a retained subtree for a replacement.

An owned UI invocation message and its typed output/request accumulator are frame-local carriers.
They are destroyed before dispatch returns and cannot enter a retained queue. Typed action values
dispatch synchronously to a validated `HandlerId`; the pending `Box<dyn Any>` plus tick-TTL lane is
deleted. A retained queue, when a workflow genuinely requires one, may contain only an explicitly
versioned code-free DTO. There is no `CallbackOrHandlerId` transition carrier or callback fallback.

### 6. Treat frame-local code as an explicit lease

A frame-local advanced Element or RenderOnce carrier that can execute patch-domain code holds a
`CodeLease` for its owner and epoch. A placement render attempt also temporarily pins its owner
Entity and every source Entity it reads. Those leases close only when the attempt is discarded or
its complete Window publication has committed and transferred all code-free products.

ADR 0342 freezes the UI-specific carrier shape: advanced Elements and their associated
`LayoutState`/`PrepaintState` occupy counted frame-arena slots; retained nodes contain sealed
`ElementRecord`, concrete kernel state, resource handles, and `HandlerId` bindings only. A Canvas
closure, retained `Widget`, `ManagedSurface` hook, vtable, or erased boundary output cannot cross
frame publication. A carrier drop panic retains its census blocker and prevents safe-point proof.

Before a live-code safe point, the runtime must:

- finish or abort the current complete Window build/publication and
  render/layout/prepaint/paint/semantics/present transaction;
- drop all frame-local user values;
- clear frame arenas and temporary registries;
- prove the frame-local carrier count is zero.

No retained cache may keep the carrier alive under a code-free wrapper.

### 7. Make Task and Subscription owner-bound

`Task` is a non-generic lifecycle handle for bounded callback-delivered asynchronous work with one
owner and epoch. Its output type belongs to the future and completion callback, not to the retained
handle, so one owner can store heterogeneous work in `Vec<Task>`. A future API that returns a typed
result to its caller must use a separately named, namespaced `JoinTask<T>` contract rather than
changing the taught `Task` semantics. `Subscription` represents a longer-lived source whose
registration and callback lifecycle are also owner/epoch bound.

An imperative Subscription started by `UpdateCx<T>` uses the current Entity owner. A declarative
Window Subscription uses the current placement child owner and stable key. Its external source is
not installed during render or prepare: prepare reserves inactive membership, the committed head
makes the binding reachable, and explicit post-commit activation starts the registration. On
replacement, current-head membership rejects old ingress before cancellation, unregister, active
callback drain, and terminal acknowledgement finish. Window scope teardown cannot overtake that
proof; it polls the placement retirement group or escalates through the declared restart policy.
The declaration identity is exactly `(placement, stable key)`, not source equivalence. Reuse
additionally requires exact equality of the complete code-free source descriptor; its derived
fingerprint is diagnostic only and is never compatibility authority. Post-commit activation
failure leaves the new head committed, marks
the binding failed and unreachable, closes any partial registration, and requests sticky restart;
an ambiguous activation is never retried.
Every Source codec declares one type-level stable kind and payload schema. Their `(kind, schema)`
pair identifies the globally canonical byte decoder used by every reconcilable source. The framework
constructs the descriptor from that identity plus the instance's executor lane and canonical
registration configuration. Instance configuration may alter what is registered, but it cannot
silently select a different payload codec; that requires a different kind or schema. This keeps
static typed decode coherent with every descriptor that can reuse an existing external registration.
The runtime retains the complete code-free descriptor and the latest activation, decode, driver,
unregister, or accounting failure diagnostic until the source record is retired. A concrete terminal
unregister failure replaces an earlier decode failure; the generic dropped-driver fallback only fills
an otherwise empty diagnostic. Persistent diagnostic summaries omit raw canonical configuration and
payloads; their adapter-supplied labels and messages are bounded and must not contain secrets.
Entity-owned Task completion and Subscription event callbacks resolve Resources from the App scope.
An Entity can have several Window placements and its owned work survives placement movement, so
capturing or guessing one initiating Window would make scope resolution order-dependent. Window-
scoped callbacks are placement-owned and derive their scope from current publication membership.

Both must provide:

- cancellation request;
- entry-gate closure so no new user callback starts;
- completion acknowledgement proving the future/callback and its drop glue have finished;
- origin-tagged results;
- deterministic late-result rejection;
- owner/category diagnostics and a bounded quiescence deadline.

The runtime seals executable work before it reaches an executor. A managed executor accepts only an
opaque owner-bound send or local driver whose constructor remains runtime-private. It cannot accept
an arbitrary future, manufacture a managed driver, unwrap the signed future, or replace the bound
dispatcher/notifier. Binding happens before publication so every accepted driver has one owner,
epoch, terminal state, and wake target.

The process-lifetime dispatcher/spawner pair is supplied only while constructing an `Application`
through a namespaced composition-root API. Safe downstream code cannot install or replace it later
and cannot retrieve the full spawner or its unique drain authority. Runtime-internal orchestration
uses crate-private clones of the bound ports. Entity Tasks and Entity/Window source activation
use that same binding. The source activation capability carries the exact Application dispatcher;
an adapter must use it for managed-driver construction and any ingress wakeup it schedules rather
than retaining an independently configured dispatcher. A publication containing source
declarations fails before commit when the binding is absent. A source-free Application remains
valid.

`Dispatcher` and the managed `FutureSpawner` are `unsafe trait` trust boundaries. Rust's safe trait
system cannot prove that an implementation and all scheduler wrappers remain process-lifetime code,
that rejection returns the exact unpolled driver, or that a close receipt covers every accepted
driver, waker, join handle, captured value, and drop path. Implementors must uphold those invariants;
safe framework code may rely on them when issuing quiescence proof. Wrapper implementations inherit
the same obligation and may not hide a patch-domain callback behind an otherwise stable executor.
The raw-future legacy trait is not granted this trust and cannot enter managed runtime ownership.

Raw-future executor adapters are an explicitly named legacy migration lane. They cannot be imported
by the vNext runtime, cannot be presented as owner-bound work, and must be deleted with the domain
ecosystem migration in U21 rather than retained as a second execution doctrine.

User or patchable work cannot detach into an unowned lifetime. Dropping a public handle does not
silently detach it; ownership transfers only through a named owner API or cancellation begins.

An OS operation that cannot be cancelled may continue behind a runtime-permanent, code-free kernel
trampoline. Its eventual completion must be a code-free envelope. It cannot retain an old typed
payload or defer old-epoch destruction until after patch apply.

A runtime-permanent Task may cross epochs only if its future, closure, state, output, vtable, and
drop path are entirely stable-kernel-owned. This is an audited exception, not a public escape hatch.

Typed Task results remain in their owner-counted Task records. Before an automatic Entity Task can
register any carrier or driver, it reserves one slot in a fixed-capacity code-free completion
mailbox. The permit follows the notification through ingress, bounded dispatch batches, and Busy
Entity deferral, so ordinary queue pressure cannot reject a terminal notification or require an
unbounded registry scan. Capacity exhaustion rejects Task start before publication. A completed
driver enters `CompletionPending`; the public Task is not finished until the result is dispatched or
discarded at the validated runtime boundary. Cancelling its handle or closing its owner marks the
result abandoned but does not report a terminal status early; record destruction acknowledges the
pending completion before destroying its typed output. Deferred and newly arrived notifications
both make bounded progress. A full or disconnected mailbox while its Application is live is an
accounting invariant failure and requests supervised restart rather than silently losing
completion.

Cancellation, driver exit, unregister completion, and terminal acknowledgement remain independent
from data payload pressure. A driver commits its terminal state before invoking the runtime
notifier. The notifier is a process-lifetime scheduling hint: it may be coalesced, may run
reentrantly, and may panic without retracting the committed terminal state. It is not itself a
patch-domain user-code carrier; the future, callback, unregister closure, waker carrier, and driver
remain accounted until their destruction has completed.

### 8. Distinguish cancellation from quiescence

Cancellation is a request. Quiescence is a proof.

An owner is quiescent only after:

- all Task and Subscription entry gates are closed;
- each external registration is detached, removed, or fenced by a code-free generation gate;
- all callback leases have drained after the entry gate closed;
- each cancellable future, unregister closure, and driver carrier has been destroyed and
  acknowledges terminal exit;
- no active execution lease exists;
- no old-origin queue entry can later re-enter typed/user dispatch;
- all worker-owned user values and drop glue have completed.

A non-cooperative worker, cancellation timeout, ambiguous external unregister, or missing
acknowledgement prevents `QuiescenceProof`. The caller follows ADR 0335 or ADR 0337 recovery policy;
this ADR never converts timeout into success.

### 9. Define the UI/live-code safe point

`LiveCodeSafePoint` is a runtime-private, non-forgeable capability. It proves only that the main UI
runtime is at a transaction boundary where closure may begin:

- event, command, handler, inbox, effect, timer, and completion dispatch depth is zero;
- no Entity or Resource borrow/update transaction is active;
- render, layout, prepaint, paint, semantics, renderer submission, and presentation ownership for
  the current frame are settled;
- all frame-local user carriers and epoch leases are dropped;
- user dispatch is gated so new work cannot begin while closure proceeds;
- the runtime coordinator owns the sole transition.

A safe point does not prove background quiescence or old-epoch zero. Those are later, separate
capabilities.

### 10. Close, detach, quiesce, snapshot, and drop in explicit order

Owner teardown uses this engine-independent sequence:

```text
safe point
-> Closing: close new-entry gates
-> cancel Tasks and Subscriptions
-> detach or unregister external sources
-> drain callback leases and destroy future, unregister, and driver carriers
-> acknowledge every terminal exit
-> issue QuiescenceProof
-> snapshot only explicitly allowed code-free data
-> reverse-topology drop typed state and code registries
-> verify carrier ledger
```

External unregister and callback drain are part of Subscription quiescence, not cleanup performed
after quiescence. An unregister operation may itself require an owner-bound driver to make progress;
the runtime therefore polls this sequence without blocking the UI thread and issues no proof until
the unregister closure, active callbacks, and driver have all exited. A terminal notification can
prompt another poll, but proof issuance reads the durable terminal state and never depends on
receiving one lossy wake.

The reverse topology is explicit: dependents and children drop before providers, scopes, and parent
owners. Drop order cannot depend on HashMap iteration.

Snapshot code runs under a restricted teardown lease. It may read the value being snapshotted and
emit code-free data, but cannot spawn work, publish side effects, reopen an owner, or acquire an
unrelated user-code lease.

### 11. Issue old-epoch zero only from the ledger

`OldEpochZeroProof` is runtime-private and can be constructed only after:

- a valid safe point and quiescence proof were consumed;
- all old-epoch typed state and code registries were dropped;
- every carrier category for the old epoch reports zero;
- all ingress paths reject the old epoch;
- there is no unresolved drop panic or unknown carrier;
- frame arenas, queues, timers, and external registrations pass their category-specific checks.

The proof records epoch, owner/category counts, ledger revision, safe-point identity, and teardown
transaction ID. It is single-use and invalidated by any new carrier registration.

No tree reset, generation increment, leak, source scan, or absence of observed callbacks is a
substitute for the ledger proof.

### 12. Fail closed on stale and unknown work

Stale handler IDs, owner generations, epochs, queue origins, scope IDs, or target IDs produce a
typed rejection and diagnostics. They do not panic in ordinary operation, search for a compatible
object, or invoke code through a stale pointer.

Closing blocks new user leases. A false zero, ledger underflow, duplicate unregister, unknown carrier,
drop panic, quiescence timeout, or category mismatch poisons the teardown transaction and prevents
proof issuance.

### 13. Keep static and TLS classification explicit

Static and thread-local storage in the patch domain is a code carrier even when its source did not
change in a particular patch. Runtime registration alone cannot reliably enumerate compiler- or
linker-produced storage.

ADR 0337 therefore requires artifact evidence and treats mutable, destructor-bearing, or unknown
static/TLS storage as restart-only. This ADR supplies the carrier category and zero-proof invariant;
it does not define the patch manifest or approve a storage class.

## Retained-Zone Policy

The normal retained zones include mounted UI structure, boundary/frame products, layout and hit-test
indexes, focus/capture state, semantics data, scene products, renderer-facing descriptors, queues,
and diagnostics.

Each retained-zone type must be classified as one of:

- sealed code-free data;
- a stable generational ID into a code registry;
- an epoch-local carrier that is explicitly dropped before safe point.

An unclassified field blocks U9 migration. Normal paths must not scan `WindowFrame.instances`,
cached subtrees, or retained parent pointers to reconstruct identity or membership; authoritative
indexes and current frame products are required.

## Supersession and Amendment

This ADR supersedes old action-hook callback storage, Model/main-thread work portions, hot-reload
reset safety, app-driver execution, cache-root closure retention, and hook-runtime ownership listed
in metadata. ADRs 0334, 0335, 0337, and 0338 carry their authoring, Extension, patch policy, and host
aspects.

ADR 0341 amends this ADR with the UI-specific `HandlerId` invocation boundary, concrete context
lifetime, signature validation, and synchronous typed-payload rule. This ADR remains the owner of
the registry, owner/epoch census, and the recursive definition of code-free.

ADRs 0342 and 0343 are normative detailed follow-ons for UI frame carriers, sealed retained node
dispatch, resource release, and virtual-list membership. ADR 0343 preserves only code-free
virtual-list products and detached subtrees: prepaint invalidates the exact owning placement, while
row code runs only in normal View rendering. These follow-ons do not replace this ADR's primary
ownership of code classification, carrier accounting, teardown poison, or old-epoch-zero proof.

ADR 0344 amends the reachability and retirement phases. Candidate Window code is counted and
reserved before visibility, one Window head activates tree products and handler/dependency
membership together, old products become stale at that linearization point, and their code carriers
are destroyed only by deferred retirement. A retirement panic cannot roll back the new head.

It amends:

- ADR 0001: effects and completions become code-free, origin-tagged runtime queues.
- ADR 0005: retained layout/input/focus mechanisms remain, but nodes cannot retain user code or
  typed state.
- ADR 0034: timers and frame scheduling remain; timer work is owner/epoch bound and late results
  fail closed.
- ADR 0141: Canvas is an advanced frame-local Element; ADR 0342 defines its one-shot phase transfer,
  sealed retained products, and code-free resource release.
- ADR 0159: diagnostics add owner/epoch/carrier census, scope/revision, Extension phase, lease, and
  recovery fields while bundles remain code-free.
- ADRs 0176-0178: liveness, windowed surfaces, and prepaint products remain, but ADR 0343 requires
  authoritative indexes, code-free outputs, exact-placement invalidation, and row construction only
  in normal View rendering.
- ADR 0184: the public execution model converges on owner-bound Task/Subscription with cancellation
  acknowledgement; patchable detach is forbidden.
- ADR 0224: cached subtree products and placement dependency products are code-free and scan-free.
- ADR 0312: Action IDs may be retained, while typed payloads are owner/epoch carriers with bounded
  lifetime; only kernel data or bytes cross epochs.
- ADR 0327: named frame phases and boundary products remain; Boundary identity is not Entity
  identity, every retained frame product obeys this ADR, and ADR 0344 gives all
  topology-dependent products one Window publication generation.

## Consequences

### Positive

- Extension teardown and live-code patching share one provable lifecycle substrate.
- Stale callbacks and late results fail closed through IDs rather than old pointers.
- Retained UI and renderer optimizations can survive normal frames without owning user code.
- Diagnostics can name the exact owner and carrier preventing teardown.
- The runtime can distinguish safe point, cancellation, quiescence, and zero instead of conflating
  them.

### Costs

- Every code-bearing allocation and external registration needs owner/epoch accounting.
- Existing detached executor and retained callback conveniences must be deleted or redesigned.
- Code-free lowering may require new DTOs and registries around currently embedded closures.
- Drop panic and non-cooperative work become restart-level outcomes for callers.
- The closed taxonomy and sealed code-free allowlist add implementation and review discipline.

## Non-Goals

This ADR does not define:

- patch candidate transport or authentication;
- a patch manifest, patch domain, root ABI, or static/TLS allowlist;
- Subsecond adapter calls or session budgets;
- Resource schema/migration policy beyond the lifecycle primitive;
- Extension visibility/rollback policy;
- the native supervisor or web reload mechanism.

Those belong to ADRs 0335, 0337, and 0338.

## Rejected Alternatives

- **Increment a dispatcher generation and continue:** stops some future starts but does not join
  running code or run its drop glue.
- **Leak the old tree with `mem::forget`:** keeps old code reachable and makes zero unprovable.
- **Trust cancellation without acknowledgement:** a future may still execute or drop after apply.
- **Store closures in retained nodes behind `Arc`:** changes ownership syntax but not epoch lifetime.
- **Let downstream types implement `CodeFree`:** permits unsound assertions about vtables, generic
  drop paths, and hidden pointers.
- **Treat an empty queue as old-epoch zero:** ignores active execution, typed state, workers,
  registries, external callbacks, statics, and TLS.
- **Detach user tasks and reject only their results:** the detached future and destructor can still
  execute old code even if output is ignored.

## Required Evidence and Gates

The contract is `Partially aligned`. U3 implements the shared ownership kernel, U4 extends that
kernel through scoped typed Resources, U5 integrates transactional Extension ownership, U6
implements owner-bound asynchronous lifecycles, and U8 adds the first Window publication,
per-placement child owners, shared Entity/Window Source activation, managed executor reservation,
the sendable and local Entity-owned Task lanes, Entity-owned Subscription delivery, and the
deferred-retirement spine.
These units still do not claim a patch coordinator or a complete retained-product proof:

`crates/fret-runtime/src/window_publication.rs` and
`crates/fret-runtime/src/window_publication/subscription_binding/` now own
placement/publication identity, render-pin
lifetime, one Window head, new-candidate abort, deferred retirement, and a persisted UI-managed
Window shutdown transaction that keeps exact placement roots until unregister/callback
acknowledgement permits Resource teardown. Publication creation enrolls the Window under the
validated UI authority, so ordinary scope or workspace shutdown cannot bypass that transaction.
There is no separate manual enrollment capability that can add a Window after restart admission
closes.
Poisoned placement owners still fence asynchronous ingress and request cancellation; the exact
pending platform-Window retirement remains resumable after restart fencing. Candidate and retired
head reaper panics are isolated. Public retirement errors expose only Window identity, and any
owner-bearing restart reason from placement-local work is normalized to the opaque
`UiPlacementWorkFailed` variant before entering the public restart gate.
Window Subscription activators move from frame-local to code-registry to active-execution census
classes, external receivers enforce message-count, per-payload, and aggregate-byte budgets,
current-head validation precedes payload
interpretation, and a runtime-issued managed-ingress capability prevents the direct Subscription
API from bypassing publication membership. All executor permits are reserved before any source is
activated; a partial reservation batch abandons every acquired permit and runs zero activators.
The post-commit swap retains exclusive `Application` authority until activation and retirement
finish, so a competing publication cannot overtake a prepared source. Source state and the reverse
Subscription index become cancellation-reachable before owner reaping can run arbitrary drop glue.
Reuse compares the complete code-free descriptor rather than trusting its fingerprint; replacement,
removal, failure, Window close, and Application shutdown fence the exact source and retain unregister
work until terminal acknowledgement. Retirement compares only with the affected Window's retained
publication rather than scanning every Window head.
Window inboxes now publish empty-to-ready transitions into one kernel-owned, per-Window deduplicated
source index. A drain consumes only ready IDs, filters and orders them through the current
publication's exact source-to-prepared-rank map, and visits zero source records when idle. Closing an
inbox removes its ready identity, while a failed drain restores only its unprocessed ready tail. A
wake panic marks accounting failure and re-enrolls the exact source while the inbox remains open, so
a late failure cannot be stranded after another host turn already consumed the prior ready ID.
`Application` now owns one construction-bound process-lifetime dispatcher/spawner pair shared by
Tasks and Entity/Window sources. Source activation receives that exact dispatcher, and the native
focus and browser visibility adapters no longer store independent dispatcher fields. There is no
public late-install or full-spawner getter. `UpdateCx::task` and `UpdateCx::task_local` each reserve
one of 4,096 completion permits plus admission to the exact Send or Local executor lane before
registering the Task carrier, submit through the infallible permit, and store typed output in the
owner-counted Task record. The driver publishes only a code-free `(TaskId, CodeOrigin)` control
envelope. Dispatch is
limited to 1,024 completions per fixed point, gives both deferred and new notifications progress,
and performs no overflow recovery or Task-registry scan. A Busy Entity leaves output, route, carrier,
and permit intact for a later boundary. Completion revalidates owner, epoch, Entity identity, and
type before entering one main-thread `UpdateCx`; handle cancellation and owner close preserve the
public `CompletionPending` state until runtime discard acknowledges the retained record. Stale
origin, mailbox-accounting failure, and callback panic remain fail-closed.
`Application::poll_async_work` now makes the host boundary explicit: one call processes at most
1,024 combined Entity Task completions and Entity source events across at most eight fixed-point
iterations, reports counts and `Idle`/`Progress`/`Yielded`/`RestartRequired`, and requires one
coalesced follow-up boundary only for `Yielded`. It does not use a tail wake to conceal additional
work. The implementation gives each runnable lane bounded progress within the shared budget. The
current production native and web launch runners consume the result once per event-loop turn
opened by `new_events`, schedule one coalesced proxy wake for `Yielded`, and refuse to spend another
runtime budget inside the same bounded effect loop. Native yielded intent remains pending until a
later turn consumes it, and forces `ControlFlow::Poll` as a fallback for Winit's documented
best-effort Windows wake. Web also retains yielded intent, queues a redraw, and selects
`ControlFlow::Poll` because Winit Web can consume a local proxy wake inside the current event batch
without opening another turn.
Entity-owned `UpdateCx::subscribe` uses the same sealed Source descriptor/activation/receiver/receipt
protocol as Window sources. The activation capability hides raw tickets, ingress, permits, and
dispatcher construction; unregister is submitted before receiver exposure, and an unfinished
activation cancels on drop. Exact owner/origin/receipt validation, synchronous driver-drop fencing,
bounded event queues, and typed decode failure fencing prevent a source from manufacturing a false
zero or retaining a receiver after its owner closes. A decode failure cancels or retires only that
source; a later publication may rebuild a retired Window binding without changing sibling sources.
`SourceCodec` fixes kind/schema/decoder at the type boundary, while the safe
`fret::sources::byte_channel` family supplies a portable ordinary-author ingress path. Live source
records retain the latest bounded failure fact, and retirement copies its code-free diagnostic
summary into a bounded runtime ring so post-retirement failures remain attributable without raw
payload or configuration retention.
`crates/fret-ui/src/publication.rs` owns an inactive UI product arena and panic-isolated Window
retirement/shutdown. Those products are not yet fully
code-free: retained callbacks and legacy tree/frame/state carriers remain outside the complete
owner/epoch classification and single-head transaction. ADR 0344 is only partially aligned, and U9
still owns the exhaustive retained-zone proof and deletion.

U9 now has an exact retained-field checker and debt ledger in
`tools/check_code_retention_zones.py` and `tools/vnext/code_retention_zones.toml`. The first
production conversion deletes the retained `TextInputInsertFilter` / `InputTextCustomFilter`
callback path and replaces it with the exhaustive, code-free `TextInputFilterSpec` value. The next
conversion deletes generic boundary `Any`/`TypeId` outputs plus the generic Canvas and
`ManagedSurface` output APIs. Boundary scene replay now retains only
`BoundarySceneFragmentProduct`: a sealed value with a prebuilt fragment-ID index whose `try_new`
constructor rejects duplicate IDs, empty chunks, and a planned-entry count smaller than the chunk
count. `CanvasPrepaintCx::clear_scene_fragment_product` makes replacement failure explicit and
prevents same-key reuse of an older product. Canvas prepaint returns a sealed
`BoundarySceneFragmentEntry` directly; the public `CanvasSceneCapture` scratch carrier is deleted.
VirtualList keeps a dedicated concrete prepaint slot whose production path resets it against the
real paint-cache key. Code Editor lowers its typed frame-local `RowSceneReplayPlan` into the sealed
product and requires a complete touch report for each selected `SceneChunk` resource closure before
replay. Missing resources evict only the stale row, fall back to direct paint, and schedule a fresh
prepaint. Docking keeps only cross-frame panel sizes in Window-owned domain state; full paint input
construction now occurs once per frame, while one paint-time layout-snapshot rebuild remains until
ADR 0342 associated frame state lands. Minimap reads laid-out child bounds directly. None depends
on generic prepaint output transport.

The retained product is deliberately boundary-local. It cannot establish complete ordered Window
frame coverage, so the former `UiTree`/`UiFrameCx` manifest projection and bootstrap UI manifest
hook are deleted rather than allowing a partial product to masquerade as authoritative renderer
input. Ordinary UI currently uses explicit `FlatCompat`; U12/U18 own the complete Window-level
producer and chunk-native performance closure.

Layout-query region metadata and revisions no longer use an element-local `Any` marker. A private
`LayoutQueryRegionStore` retains sealed records behind stable private IDs, and the view-cache build
product records exact code-free region membership. Registration and membership are derived only
from the accepted `AnyElement` tree or authoritative mounted `WindowFrame`; constructing and then
discarding a region cannot grant it cache-backed lifetime. Its candidate record expires after a
complete absent frame unless another accepted product names it. Cache hits replay membership
directly, propagate inner hits into active ancestor builds, and preserve still-mounted nested cache
products when an outer cache skips authoring. Retained virtual-list reconciliation replaces
membership from the authoritative post-reconcile frame subtree, so newly attached or keep-alive
rows join the cache product while removed rows cannot be revived by stale membership. Records
missing for a complete frame are destroyed and cannot restore an old revision by key. The
mounted-subtree preservation walk remains a U9 scan debt rather than the target product shape.

View-cache typed-state membership now preserves explicit access provenance instead of caching bare
`(GlobalElementId, TypeId)` keys. An element-identity access survives only when that exact identity
is present in the accepted element closure; an owner-scoped slot survives only when the slot owner
is in that closure. Authoring parent edges close accepted descendants back to their legitimate
scopes, while a public raw identity with no parent edge must itself be accepted. Cache-hit replay
transfers the same provenance into an active retained-row product, so nesting the two retention
owners cannot widen lifetime. This fixes candidate selection; the retained `TypeId` keys and typed
`Any` state remain explicit U9 debts rather than final code-free products.

`SelectableTextState` is the first state family removed from those generic maps. A private concrete
two-frame store in `elements/runtime/kernel_state.rs` owns the sealed selection, caret, drag, and interactive-span data behind exact
`GlobalElementId` keys; the retained products carry only the exhaustive
`KernelStateMembership::SelectableText` value. Cache reuse first inherits that code-free membership,
then authoritative mounted topology filters it, and only then may the previous state generation be
promoted. Membership uses set semantics, so cache replay and topology filtering remain linear in the
number of stateful descendants. Current-frame root resolution prevents a stale rendered reverse
index from reclaiming a rebound element, while paint-cache replay records the accepted current owner
before promotion. Retained-row membership may update only an active or already-materialized current
product; it cannot manufacture a partial product that shadows complete rendered-product replay.
Missing topology clears membership, and missing state drops after one complete frame without
resurrection. The public raw state-access exports and public `SelectableTextState` type are removed;
external component tests assert rendered interactions and final model outcomes without a state-query
escape hatch. A configuration-driven source gate binds the exact state definition and canonical Rust
paths, then rejects any future `SelectableTextState` use through legacy generic access, production
Rust type aliases, or ordinary/UFCS `TypeId::of`, including import aliases and module re-exports
without conflating same-named foreign types. This is a tracer for the remaining kernel families, not
an exemption for the two generic `Any` maps.

`VirtualListState` is the second state family removed from the generic maps and public surface. Its
private `virtual_list/state.rs` definition carries only concrete scroll/window fields plus
code-free indexed measurements. The measurement product is the sole retained owner of the stable
item-key cache, preserving measured sizes across reorder without duplicating keys in the outer
state. Transactional reconfiguration updates count, keys, and known measurements before building
the final index, avoiding two or three consecutive full rebuilds. The outer state no longer mirrors
item count: fixed and indexed modes report it from their active metrics product. Entering measured
mode from fixed or known mode clears non-measured size provenance, while measured-to-measured keyed
reorders retain actual layout measurements. A retained Fenwick index answers offset and extent
queries without subtree scans. The previous third-party `Virtualizer` value
retained estimate and key callback trait objects in its options; `fret-ui`
therefore replaces that cross-frame value with the data-only kernel index and drops its direct
`virtualizer` dependency. Cache and retained-row products carry only
`KernelStateMembership::VirtualList`, and the migrated-state gate prevents generic access,
aliases, or `TypeId` dispatch from restoring the old carrier.

Explicit command-availability fallback roots no longer piggyback on
`ViewCacheBuildBoundaryFrame`. A private `ActionRouteFallbackRootStore` retains only sealed
`ActionRouteFallbackRootId` values and advances them through the same rendered/candidate frame
lifecycle. Cache reuse touches the store for every accepted mounted descendant, including ordinary
containers, while cache-key replay remains restricted to actual `ViewCache` boundaries. This keeps
fallback membership alive without retaining action hooks or teaching a non-cache element to own
cache metadata. The mounted-subtree touch remains part of the same U9 scan debt.

Retained virtual-list rows now publish accepted products through a dedicated
`RetainedSubtreeBoundaryStore`; its scope stack is independent from the view-cache stack and can
never become an observation owner. Candidate authoring records identity-to-parent edges and marks
each state access as exact element identity or owner-scoped synthetic slot. Only identities
reachable from the final accepted element tree, plus synthetic slot state owned by that accepted
identity closure, enter the retained product.
An accepted element seeds the closure even when a public `AnyElement::new` root has no authored
parent edge. A non-empty accepted set also seeds its retention boundary, preserving legitimate
boundary and synthetic-slot state; if replay validates no element, neither the boundary nor any
scope state is touched. Constructed-and-discarded branches are rejected, and replay resolves
reusable elements before it touches state or identity liveness. Model, global, environment, and
layout-query observations never belong to the synthetic row boundary. Normal authoring attributes
them to the active nearest `ViewCache`; post-layout mini reconciliation attributes newly
constructed rows to the mounted list host. This avoids mutating a cache fingerprint after that
cache has already finalized for the frame. Detached-period dependency freshness remains open under
ADR 0343.

At this checkpoint the checker validates 129 exact retained fields, binds sixteen retained owners
to field-inventory digests, records four exact temporary field debts plus three incomplete-owner
coverage debts, and rejects drift across twenty-six removed production identifiers while scanning
6,869 Rust files. It also freezes two migrated element-state families against legacy generic access
and `TypeId` dispatch. Normal mode accepts those seven explicitly named migration debts;
`--require-zero-debt` rejects all seven. The complete retained `TextInput` editor-state graph is
recursively classified as kernel data: all fifty fields resolve through sealed framework DTOs,
stable IDs/tokens, scalars, strings, or recursively checked standard containers. `RefCell` and
standard collection defining-module spellings are accepted only through exact standard-library
paths or unambiguous imported bindings; a local `std` impersonator cannot hide a callback. Exact
zones and debts are the single field-classification source for retained owners;
`fully_analyzed_fields` is reserved for nested owner fields without an independent zone. Owner
analysis is reused for exact-zone validation rather than recursively traversing the same field
twice. The rendered and candidate legacy-global observation maps retain only process-unique
runtime-issued `LegacyGlobalId` values. `TypeId`, type names, and typed values remain inside the
runtime-owned `LegacyTypedState` arena; the UI lowers the frame-local changed-`TypeId` list to those
IDs at invalidation ingress. The identity has no public constructor, is hidden from
the taught authoring surface, and exists only until U21/U23 replace legacy globals with exact
Resource dependencies and delete the compatibility arena. The sealed scene product and its nested
`SceneChunk` graph
are fully recursively classified. `TextInputProps`, `BoundTextInput`, `TextAreaProps`,
`BoundTextArea`, `ResizablePanelGroupProps`, and `BoundResizablePanelGroup` retain only stable
`ModelId` values. Their core constructors accept that identity explicitly; application- or
View-owned state remains responsible for the strong owner, and typed kernel access neither increments
the strong count nor resolves after final release. Text
bindings distinguish uninitialized, live, temporarily unavailable, and stale states: an
`AlreadyLeased` access failure disables ingress and cancels registered text timers without
treating a still-live model as released, then recovers on the next successful observed read.
Same-node rebind clears the prior editor buffer before ingress, while final owner release clears
exposed text, selection, IME, asynchronous clipboard, and pointer-selection state and rejects
keyboard, command, platform-text, and accessibility mutations. The resizable binding applies the
same ownership rule to drag state: rebind or final owner release clears cached geometry and hover
state, then releases the matching pointer capture before it can apply an old grab offset to a
replacement model. A terminal pointer event also releases capture before attempting a model read,
so transient `AlreadyLeased` access cannot strand an ended drag. Migrated recipe and component
structs retain only the ID. ID-backed `Textarea` and `ResizablePanelGroup` constructors accept
`ModelId` exactly; passing a last strong `Model` owner by value is ill-typed instead of compiling
into an immediately stale component. Legacy conversion traits remain only on components that
intentionally retain their own strong model during the U21/U22 migration.
This exact-ID constructor is a migration surface, not the final authoring doctrine. It intentionally
solves retained ownership before the legacy-state-to-Entity consumer wave, but that raw identity erases `T`:
an otherwise unconstrained floating-point model can compile as `Vec<f64>` and fail only when the
retained binding expects `Vec<f32>`. U21/U22 therefore replace public raw-ID controls with typed
Entity-derived inputs that preserve `T` through lowering; only the internal retained product keeps
the code-free ID. Wrong state types must fail at compile time rather than becoming stale runtime
bindings.
Window overlay requests, cached declarations, active open-state records, toast-layer specs, and
retained toast callbacks likewise carry only `ModelId`. Stale modal identities close on the next
frame, while stale toast identities no-op; lifetime regressions prove that either cache can outlive
the author handle without extending its lifetime. Exact external
`smol_str::SmolStr` trust additionally requires the expected registry package and version from
Cargo metadata; local modules, extern aliases, dependency aliases, and path/git/registry
substitutions fail closed.
Production `Node` no longer owns a behavior trait or trait object. It carries the sealed
`NodeKernel::Element` variant, and every shipping phase enters through inherent methods on
`ElementKernelState` or another concrete kernel type. Focused mechanism probes use the separate
`#[cfg(test)] TestNodeBehavior` trait, which is absent from production compilation. All 26 `Node`
fields now have exact retained-owner coverage, and the recursively sealed `ElementKernelState` data
graph contains no user code or drop glue. This closes production dynamic-dispatch retention and the
Node owner-coverage debt. `ElementKernelState` now owns exactly three recursively sealed blocks:
an exact `ElementRecord`, `KernelLocalState` for concrete text and panel interaction state, and
`KernelPhaseProducts` for caches, resource handles, transforms, and derived phase flags. The
retained record currently contains only stable `GlobalElementId` plus the exhaustive
`KernelElementKind`; it is installed when an element node is created and replaced through one
UiTree operation on reuse. Same-identity kind replacement preserves the identity binding generation,
while an element rebind advances it. The callback-capable current-frame owner is now named
`FrameElementRecord`, so it cannot be confused with the code-free retained record. Phase entry
rejects a frame element or kind that disagrees with the retained record. Command dispatch,
command availability, and platform text-input operations are the first phase families to route
from that retained kind. One exhaustive `KernelElementKind` capability table projects sealed
`KernelCommandRoute` and `KernelPlatformTextInputRoute` values for the exact built-in capability.
Command routes
project typed current-frame props only when current-frame identity and kind agree with the retained
record. Platform text routes first validate the same retained/frame identity and kind contract,
then select only the exact retained TextInput or TextArea local slot. `TextInputRegion` query, edit,
and post-paint snapshot paths use that validated frame projection too; a stale Region frame behind
a non-text retained kind is rejected before any old hook can run. Platform text-input capability no
longer depends on a layout-produced boolean. Source policy forbids either static family from calling
the universal `ElementInstance` dispatcher. A production-wide exact reference inventory also binds
the dispatcher and both raw frame-record accessors, including explicit aliases and cross-module
re-exports, so moving a forbidden route into a sibling helper cannot evade review. This establishes
the record spine and two static phase families
without claiming the final style, semantics, handler, and portable-product payloads. Layout,
event, observer, accessibility, semantics, scroll, prepaint, measure, and paint routing, code-free
release batches, safe-point proof, and old-epoch-zero proof remain open.

The latest owner-closure checkpoint records 131 unique exact retained fields, eighteen retained
owners, two exact field debts, zero owner-coverage debts, forty-five removed identifiers, four
migrated element-state families, two generic-state boundaries, nineteen exact generic-access
definitions, and three exact universal-dispatch definitions across 6,872 production Rust files.
All 76 `WindowElementState` fields are now accounted
for: 74 recursively close over code-free
values, while `rendered_state` and `next_state` remain explicit exact debts. Borrowed references are
rejected anywhere in a recursively analyzed retained graph; the three identity-diagnostic source
filename carriers therefore own `Arc<str>` values copied at their retention boundaries. Exact
standard-library `Mutex` and `AtomicUsize` paths are recognized as closed-value containers, but
their generic arguments still recurse and cannot conceal a callback. Standard `Cow` remains a
borrowing carrier and is rejected through exact import, alias, glob, or qualified-path resolution;
a local type merely named `Cow` receives normal nominal analysis. Import provenance is resolved per
item and lexical brace scope, with inline-module boundaries preventing a block or sibling import from
authorizing an unrelated retained field. The same scope model binds aliased `Drop` implementations.
Name lookup walks from the innermost visible layer outward: a layer's declaration or explicit import
wins within that layer, its glob is resolved before any outer import, and unrelated block-local names
cannot shadow a retained owner. Retained-type analysis, `Drop` indexing, migrated-state references,
and generic-state boundary calls all consume this one resolver. Inline module surfaces carry their
nominal module path, so a local glob resolves the actual definition instead of borrowing an outer
standard-library provenance or relying on terminal-name guessing. Destructor indexing resolves the
implemented trait identity, so local aliases and cross-module re-exports of `Drop` cannot hide drop
glue.

The production source gate is split into one-way modules for immutable contracts, Rust syntax,
reference resolution, shared reference scans, retained-type policy, and migrated-state enforcement;
none imports the CLI composition root. Generic-state and universal-dispatch access no longer use a
terminal identifier list as policy identity. Each accessor is bound to one exact source/function,
Cargo package root, and canonical local Rust definition path. Methods bind the nominal `impl` owner
rather than a public re-export or implementation file. Direct paths, lexical aliases, re-exports,
function-namespace globs, explicit UFCS, simple local function-item bindings, and fully classified
method names share that index. Unrelated same-named functions and identical `crate::` paths in
another package remain outside it, while missing, ambiguous, empty, or misbound definitions fail
closed. The former identifier-list fields are rejected as invalid policy rather than accepted as an
implicit compatibility format. Candidate-name closure is only a prefilter before exact resolution,
not a correctness boundary.

Strict mode now rejects exactly those two field debts. This remains partial evidence: the remaining
universal `ElementKernelState` phase families, completion of the record beyond its identity/kind
spine, code-free release batches, and the complete Window product are still open.

The Window-owned `Vec<Vec<AnyElement>>` scratch pool and its take/restore APIs are also deleted.
Element child vectors now die with the active frame path instead of crossing frames solely to reuse
capacity. Retired diagnostics and parsers for that pool are not compatibility contracts. A future
allocation optimization must be a classified epoch-local carrier whose lease reaches zero before
patch authorization.

The arbitrary element-state lag ring is also deleted. A typed migration value can move only from
the immediately previous frame through normal access or explicit view-cache membership; otherwise
the next frame boundary destroys it. This removes one cross-frame user-vtable/drop-glue carrier but
does not bless the remaining `rendered_state` and `next_state` maps. Those maps remain exact U9 debt
until Entity/View, Resource, or sealed kernel state owns every value.

Outside-press default prevention no longer uses those maps as a same-dispatch mailbox.
`LayerInteractionLastRequest` and its unobserved Escape write are deleted. Preview dispatch now
collects the exact start node's prevented `DefaultActionSet` on the stack and returns it to the
mouse or delayed-touch caller; `DefaultAction::ClearFocusOnOutsidePress` determines whether the
caller-owned focus-clear action runs. The receipt allocates nothing, retains nothing, and needs no
tick or element-state identity. The removed carrier is tombstoned so it cannot return under its old
name. This closes one code-free generic-state consumer, but the callback-bearing
`LayerInteractionActionHooks` family remains part of the HandlerId migration debt.

`WindowFrame` element identity lookup no longer scans every mounted record. The frame owns one
`FrameElementRecordStore` that updates its `NodeId -> FrameElementRecord` product and
`GlobalElementId -> NodeId candidates` reverse index through the same insert/remove boundary.
Replacing a node removes its previous identity binding, removal clears the reverse binding, and a
duplicate element identity fails closed instead of selecting an iteration-order winner. A cache-hit
retained-list reconcile may use the frame index only as a seed; `UiTree` must still prove that the
candidate has the requested identity and is attached to the live layer forest before use. A
10,000-record regression visits one reverse-index candidate, and the retention source gate rejects
any `.instances.iter()` traversal in declarative lowering. Policy validation and source matching use
the same Rust lexer, including multi-character punctuation, so accepted token policies cannot pass
without being enforceable. This closes the exact frame-element lookup scan; it does not satisfy the
remaining subtree membership, observation, virtual-list transaction, or complete Window-product
gates.

The sealed Scroll family now demonstrates the latter route for its complete mechanism graph.
`ScrollState` lives in private `scroll/state.rs` and concretely owns the measure probe cache, layout
probe cache, last authoritative extent, and deferred-probe DTO that previously occupied three
additional generic element-state kinds. All are code-free, share the exact Scroll membership, and
retain their existing per-frame cache expiry. The six removed auxiliary state/key identifiers are
tombstoned by the retention policy. This reduces generic access production references but does not
relax or reclassify either remaining typed-`Any` field debt.

Pointer transactions are a Window-scoped, short-lived `UiTree::pointer_gestures` ledger, not
retained node state. `PointerGestureLedger` owns entries keyed by exact `(PointerId, MouseButton)`
and by each participating `NodeId`. PointerRegion and Pressable entries carry only four code-free
hit classifications plus owner-space down position. Scroll and VirtualList entries carry only
code-free touch-pan start/previous positions, threshold state, and capture ownership. Pointer Down
records even without a user hook. Matching Up takes the individual owner, while top-level real Up
and Cancel cleanup removes every remaining owner before a stopped capture hook or a panic can strand
it; Cancel removes all buttons only for the matching pointer. Rebinding a tree to a different Window
clears the ledger. An entry remains valid only while its owner is continuously reachable from the
active input forest: child detachment, base-root replacement, visible or hit-testable layer
deactivation, and activation of a blocking overlay prune invalid owners. Compatible same-kind cache
hits preserve entries, while a direct participating-kind transition cancels the former transaction.
A touch-pan Down remains live across ordinary rendered frames until Move crosses the threshold or a
physical terminal/topology event ends it. Synthetic capture-switch Cancel does not end the physical
gesture. The node-kernel extraction guard restores the extracted kernel before a hook panic resumes. The
generic public `PointerRegionState` and private `PressablePressTracking` and
`TouchPanScrollTracking` carriers are deleted. Alias-aware source boundaries permit only
`PressableActionHooks` in Pressable dispatch and prohibit every generic element-state access in
scroll dispatch. An exact production-wide reference inventory additionally rejects moving a generic
accessor into an unlisted sibling helper. Material indication owns visual pointer-origin history in recipe-local
`IndicationRuntime` through an explicit observer. The later sealed `NodeKernel::Element` carrier
removes the production
`Node::widget` trait object; its test-only probe branch does not enter the shipping graph.
The compatibility-only `FixedSplit` surface and `compat-retained-widgets` feature are deleted, and
the remaining in-tree example now lowers the same split through declarative `Flex` elements.
The production behavior trait and zero-consumer `ResizableSplit` implementation are deleted rather
than retained as compatibility layers. `CommandScope::FocusedNode` replaces the misleading
`CommandScope::Widget` name and preserves the same focus-rooted bubbling behavior. The remaining
phase-dispatch and state-decomposition work is explicit ADR 0342 debt rather than hidden behind a
renamed trait.

- runtime-scoped generational `OwnerId`, monotonic checked `CodeEpoch`, mandatory `CodeOrigin`,
  atomic descendant fencing, mergeable overlapping close roots, per-placement child lifetime
  owners, and descendants-first owner teardown in
  `crates/fret-runtime/src/{owner.rs,code_epoch.rs,application.rs}`;
- a generational owner/epoch handler registry plus origin-bearing command/effect queues that reject
  stale or closing origins before dispatch in
  `crates/fret-runtime/src/{code_registry.rs,handler.rs,origin_queue.rs,commands.rs,effect.rs}`;
- carrier accounting for active execution, frame leases, typed Entity state, code registries, and
  origin queues, including permanent ledger poison on duplicate unregister or inconsistent counts,
  in `crates/fret-runtime/src/census.rs`;
- generational Resource scopes and slots whose typed values are registered before publication,
  whose read/update/snapshot/decode callbacks hold active execution leases, and whose rejected
  provider values remain caller-owned in `crates/fret-runtime/src/resource/`;
- owner-bound Tasks, Subscriptions, callback ingress leases, stale-completion envelopes, bounded
  quiescence deadlines, and runtime-private `QuiescenceProof` issuance in
  `crates/fret-runtime/src/{task.rs,task_future.rs,subscription.rs,subscription_driver.rs,
  task_group.rs,origin.rs,platform_completion.rs}` and
  `crates/fret-runtime/src/{task/entity_completion.rs,application/entity_task.rs,
  application/entity_subscription.rs}` and `crates/fret-runtime/src/subscription/source.rs` plus its
  bounded Entity event queue and Window inbox modules;
- opaque `SendDriver`/`LocalDriver` construction plus the managed-driver-only `FutureSpawner` and
  infallible-after-reservation `SendDriverPermit` port in
  `crates/fret-runtime/src/execution.rs`, with Tokio/wasm implementations in
  `ecosystem/fret-executor/src/lib.rs`; `Dispatcher` and `FutureSpawner` are explicit unsafe trust
  boundaries. Only a successful drain proves driver/reservation exit; an error is a fail-closed
  restart/full-reload result. As with every Rust Future, drain progress assumes a conforming task
  Waker whose notification path does not panic; panic isolation cannot synthesize a replacement
  scheduler wake. The separately named legacy raw-future lane remains frozen to the Query/Mutation
  migration budget and removal unit;
- terminal-state-before-notifier ordering, panic-isolated notifier/drop paths, executor close/drain
  receipts, and Extension transaction quiescence integration in
  `crates/fret-runtime/src/{driver_exit.rs,application.rs,extension/}` and
  `ecosystem/fret-executor/tests/`;
- unwind-safe Entity/handler/Resource execution and panic-aware reverse teardown that finishes
  independent cleanup before resuming the first panic; a failed destructor retains its census
  blocker, and a secondary panic payload cannot interrupt later teardown;
- focused proof in crate-internal `crates/fret-runtime/src/window_publication/tests/` and
  `crates/fret-runtime/src/subscription/{lifecycle_tests,lifecycle_test_support}.rs` plus
  `crates/fret-runtime/tests/{application_lifecycle,code_epoch_ownership,
  entity_lifecycle,entity_task_authoring,entity_subscription_authoring,handler_registry,
  resource_scopes,resource_observation,resource_epoch_migration,task_lifecycle,
  stale_completion}.rs`, including
  stale-generation, false-zero, parent-subtree, cancellation/close races, unregister/callback
  drain, Window source reuse/replacement/failure/shutdown, executor reservation/close races,
  notifier and drop panic isolation, non-cooperative timeout, stale platform completion, rejected
  ownership, queue rejection, and 10,000-sibling unlink outcomes. The raw Subscription lifecycle
  harness is crate-internal because tickets, ingress, and direct Application registration/invocation
  are mechanism capabilities rather than public authoring APIs;
- repository-wide async lifecycle policy in `tools/check_vnext_async_lifecycle.py` and
  `tools/vnext/async_lifecycle_policy.toml`, including unsafe-trait and opaque-constructor checks,
  protected Task/Subscription/driver detach-surface checks, exact source-file, canonical-owner,
  `subscription-raw-surface` rejection of public raw tickets, ingress, and direct Application
  registration/invocation methods,
  and full-signature allowlisting of the composition constructor and driver builders, rejection of
  every production runtime-owner `Dispatcher`/`FutureSpawner` implementation visible in source
  tokens (including aliases in every block scope, projections, const blocks, and literal local
  macro definitions), plus fail-closed rejection of local parameterized macro calls carrying a
  transitive protected execution-capability or managed-driver name. The only production macro
  exceptions bind the exact source file, one unconditional attribute-free top-level macro
  definition, its whitespace-insensitive SHA-256, absence of same-name or glob imports, and the
  exact unqualified top-level invocation multiset. Every item-bearing block is scanned for inline
  and out-of-line module edges. Top-level explicit `#[path]` candidates use the source-file
  directory while default candidates use the logical module directory; direct and conditional
  paths on inline modules rebase every nested candidate. Only the attribute list after a
  `cfg_attr` predicate is interpreted, nested `cfg_attr` values recurse, and default paths remain
  candidates under conditional overrides. Together these paths form a conservative reachability
  graph. An unparseable path attribute, including an escaped ordinary string whose Rust value is
  not decoded exactly, disables test-source exclusion rather than hiding a possible production
  source. A source is removed before type-graph, public-surface, alias, implementation, and macro
  analysis only when every resolved path from a production root crosses `cfg(test)`; production
  reachability always wins, every owner root's `lib.rs`/`main.rs` remains an explicit production
  anchor, and a path segment named `tests` grants no exception by itself.
  Name-independent rejection of
  public method/trait/free-function execution-port leaks, transitive named-type/import wrapper and
  associated-type leaks across runtime modules, public value/extern-function leaks,
  rejected-result ownership, discarded spawn checks, legacy Query/Mutation
  budgets, and receiver-independent method/UFCS direct-dispatcher budgets.

The repository checker is a source-contract gate, not a general Rust macro-expansion verifier.
Local declarative macro definitions and protected arguments are source-visible and covered by the
rules above. A dependency-defined declarative or procedural macro could synthesize an
implementation that has no corresponding source token. Such a macro is forbidden in the runtime
owner by this ADR and must be rejected in dependency review; the `unsafe trait` contract remains
the semantic trust boundary. Do not cite the lexical gate alone as proof about arbitrary external
macro expansion.

Full alignment still requires all of these to pass:

- carrier canaries for every taxonomy category and a category-complete census fixture;
- sealed code-free compile tests and negative tests for closures, trait objects, typed `Any`, user
  drop glue, patch-domain generic storage, and raw pointers;
- owner/slot generation and ABA/stale-ID tests;
- final U13/U19 native/web host composition and fixed-point join tests for the implemented
  send/local Entity Task and Entity/Window Source lanes after the current legacy launch path is
  replaced;
- Closing entry-gate races across handlers, Entity updates, timers, queues, and renderer frame
  phases;
- host-specific external registration fencing and target-runner join tests;
- complete native/web source families and target-runner join tests beyond the narrow typed
  `ViewCx` focus/visibility adapter tracers;
- reverse-topology teardown, drop panic, ledger underflow, duplicate unregister, and false-zero
  failure injection;
- safe-point tests proving zero dispatch depth, zero frame leases, no active borrow, and settled
  presentation ownership;
- source/type policy gates proving retained products and normal queues contain no patch-domain code;
- warmed 10k identity/membership tests with zero parent-repair or retained-subtree scans;
- diagnostics that report owner, epoch, carrier kind, count, creation category, deadline, and
  recovery decision without serializing application payloads.

U6 completes the portable Task/Subscription cancellation, acknowledgement, unregister, and
quiescence substrate. U9 owns code-free retained products, U10 owns complete safe-point and
old-epoch-zero coordination, and U13/U19 own target-host registration fencing and joins. U10 must
also replace the public per-slot destructive Resource snapshot seam with a runtime-private,
single-use teardown transaction capability. Until those slices land, the U3-U6 mechanisms must not
be described as a complete safe point, atomic epoch transaction, or live-code proof.

## Current Evidence Requiring Replacement

- Current hotpatch worker/apply path:
  `crates/fret-launch/src/runner/desktop/runner/hotpatch.rs`
- Current runner reset ordering:
  `crates/fret-launch/src/runner/desktop/runner/mod.rs`
- Current example reset/leak path: `apps/fret-examples/src/hotpatch.rs`
- Current execution surface: `crates/fret-runtime/src/execution.rs` and
  `ecosystem/fret-executor/src/lib.rs`
- Current element/callback storage: `crates/fret-ui/src/element.rs`,
  `crates/fret-ui/src/elements/runtime.rs`, and `crates/fret-ui/src/tree/node_storage.rs`
- Window-scoped gesture ledger and recipe-owned indication consumer:
  `crates/fret-ui/src/tree/pointer_gesture.rs`,
  `crates/fret-ui/src/declarative/host_widget/event/pointer_region.rs`, and
  `ecosystem/fret-ui-material3/src/foundation/indication.rs`
