# ADR 0341: Capability-Scoped UI Handler Contexts and Owner-Bound Listeners

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "partially-aligned",
  "vnext_contract_domains": [
    "ui-handler-contexts"
  ],
  "supersedes": [],
  "amends": [
    "0334",
    "0336",
    "0338"
  ],
  "amended_by": [
    "0344"
  ]
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Partially aligned

Date: 2026-07-15

Last amended: 2026-11-01

Decision owner: UI handler context authority, owner-bound View listeners, typed UI invocation,
handler signature validation, and the callback-code/retained-product boundary.

Implementation status is maintained only in
[`IMPLEMENTATION_ALIGNMENT.md`](IMPLEMENTATION_ALIGNMENT.md). Execution state belongs to the
[active plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) and
[workstream](../workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json).

## Context

Object-safe action-host traits exposed framework seams, mutable application/model access, and
downstream implementation of invariant-bearing capabilities. Callback closures and typed payloads
could remain in retained products, while ordinary Views manually captured weak Entities even though
the renderer knew the current owner.

Fret adopts GPUI's ergonomic Entity-bound listener outcome but not a general mutable application
root. Executable code belongs to an owner/epoch registry; retained products carry IDs; each
invocation receives only the authority required by its handler kind.

## Decision

### One validated invocation boundary

```mermaid
flowchart LR
    A[Retained HandlerId + sealed binding] --> B[UI coordinate and binding validation]
    B --> C[Owner, epoch, slot, kind, route, signature validation]
    C --> D[Frame-local typed invocation]
    D --> E[Concrete capability context]
    E --> F[Callback]
    F --> G[Typed result + semantic requests]
    G --> H[Destroy invocation/context/output before return]
```

All fallible validation precedes context construction and user code. Stale owner, epoch, slot,
target, publication, binding, kind, route, or signature fails closed with typed diagnostics. There
is no callback fallback or retained-subtree search.

No public action host object, adapter, extension trait, forwarding alias, or downstream context
constructor exists.

### Concrete context family

`fret-ui` owns these event-time types:

| Context | Use | Authority |
| --- | --- | --- |
| `ActionCx<'a>` | Activation, hover, timer, command, ordinary actions | Checked Entity read/update, scoped Resource read, common semantic requests |
| `FocusActionCx<'a>` | Keyboard, focus, focused command | `ActionCx` plus semantic focus operations |
| `DragActionCx<'a>` | Internal drag callbacks | `ActionCx` plus code-free drag observation/transitions |
| `PointerActionCx<'a>` | Pointer, wheel, pinch, regions | `ActionCx` plus focus, bounds, capture, cursor, typed invalidation, drag initiation |
| `CommandAvailabilityActionCx<'a>` | Availability queries | Read-only Entity/Resource/focus/input/target snapshots and typed answer |
| `ExternalDragActionCx<'a>` | External drag/drop | `ActionCx` plus code-free negotiation |
| `TextInputQueryCx<'a>` | Platform text/geometry queries | Read-only text, geometry, selection, composition, Entity, and Resource snapshots |
| `TextInputEditCx<'a>` | Text/IME edits | Checked target Entity update plus narrow text-edit protocol and typed outcome |

Text query and edit contexts remain separate. These specialized types live in focused APIs and do
not enlarge ADR 0334's ordinary noun budget.

### Authority is structural and non-extensible

Contexts have private fields, integration-only constructors, synchronous lifetimes, and are
`!Send`, `!Sync`, and non-`'static`. Public APIs provide no capability supertrait, blanket extension
trait, `Deref`, downcast, `Application`/Model access, raw effect queue, or implementation hook.

Shared code may use private sealed helpers. Repeating a small set of inherent methods is intentional:
the visible concrete type is the authority boundary.

### Common action operations are semantic

Mutable contexts may expose Window/target identity, closure-scoped typed Entity reads, one checked
Entity update through `UpdateCx<T>`, scoped Resource reads, redraw/frame scheduling, and semantic
timer/clipboard/command/action/share/open-URL requests.

An Entity update entered from an admitted UI invocation constructs `UpdateCx<T>` with that
invocation's exact Window scope for Resource resolution, including its Workspace and App fallback
chain. The context still exposes no raw scope or placement authority. Entity Task and Subscription
callbacks have no unique Window and therefore continue to resolve through the App scope.

Every invocation owns one frame-local pending request batch; handlers do not manufacture raw
effects. Action-context request methods append to that batch, while a returned typed outcome is
merged into the same batch only after the callback returns `Ok`. An author error or panic discards
both context-built and returned requests. Protocol-defined duplicates coalesce and conflicting
requests fail before batch acceptance rather than racing by call order. `UpdateCx` itself has no
semantic request batch. Direct Resource mutation, direct Entity creation, Task/Subscription
creation, and arbitrary transient key/value stores are absent from action contexts. When an owner-
bound `UpdateCx` permits an operation, including dynamic Entity allocation, the handler enters
through the checked Entity update.

### `ViewCx::listener` is the ordinary path

```rust,ignore
button().on_activate(cx.listener(|view, event, cx| {
    view.count += event.delta;
    Ok(ActivateOutcome::none())
}))
```

The final context is `&mut UpdateCx<V>`. The receiving API determines event and result types. The
author captures neither the current Entity nor a WeakEntity.

Rendering reserves a pending handler for the current Entity owner, generation, epoch, and typed
signature in the detached Window candidate. Preparation installs it inactive; the Window head makes
the handler and advertised binding reachable together. Invocation validates all coordinates, opens
exactly one Entity update, calls `|view, event, cx|`, advances one revision, invalidates current
placements, commits typed result/semantic requests, and restores invariants before propagating panic.

Each pending handler and advertisement share an opaque monotonically allocated site coordinate
within the candidate. Preparation joins by exact site, rejects missing/duplicate/extra sites, then
strips the coordinate before publication. Kind, declaration order, vector position, registry slot,
and traversal order are never association keys. Subscription callbacks use the same preparation
association while separately validating their source attempt.

If callback code panics after update entry, ordinary Rust mutation remains, the revision advances,
placement invalidation occurs, result/requests are discarded, and panic resumes. Fret does not
claim generic mutation rollback.

### Typed outcomes and failure classes

The receiving control fixes the callback result protocol. Ordinary stateful activation accepts a
`Result<ActivateOutcome, ActionFailure>` rather than erasing every result to `()`:

```rust,ignore
button().on_activate(cx.listener(|view, _reason, cx| {
    view.save(cx)?;
    Ok(ActivateOutcome::dispatch(SAVE).focus(view.editor_focus()))
}))
```

`ActivateOutcome` is a sealed, code-free, move-only bundle of semantic requests. It may request
command dispatch, focus transfer/restore, Dialog or Window close, or another receiving-protocol
operation explicitly approved here. The bundle is bound to the exact Window, publication,
placement, and target that admitted the invocation. It is revalidated before requests become
visible; it cannot retarget another placement after nested state changes. The whole bundle is
accepted all-or-none into a frame-local accumulator before its first request is emitted. Acceptance
preflights command availability, receiving-protocol support for every request kind, the presence of
the required request sink, and exact current-publication membership for every target. Disabled
commands, unsupported request combinations, and missing or stale focus targets are ordinary
`ActionFailure`s with zero applied requests. An accepted accumulator drains in the frozen order
command then focus. Failure after draining begins enters structured recovery, may follow already
applied requests, and does not imply transactional rollback. Activation and overlay-dismiss
receivers use this same preflight/drain boundary rather than maintaining protocol-specific commit
loops. This request bundle is not general mutable Window access and cannot contain callbacks,
arbitrary effects, host values, or renderer handles.

`fret-ui` owns both `ActivateOutcome` and `ActionFailure` because receiving controls consume this
protocol below the facade. `fret` only re-exports the types through its focused authoring support and
may provide domain-error conversions or diagnostic presentation; no UI mechanism depends upward on
the facade. `ActionFailure` is the structured diagnostic envelope for an author/domain or request-
merge failure in that synchronous action. It carries a stable author code, message, and approved
code-free fields; domain errors map into it explicitly before returning. It does not use
`Box<dyn Error>` as the taught contract or retain an arbitrary source error value. A conflict between
context-built and returned requests is classified here before batch acceptance rather than promoted
to runtime recovery. Invocation distinguishes three failure classes:

1. Admission failure from stale owner, epoch, publication, placement, target, or signature prevents
   callback execution.
2. An author-returned or request-merge `ActionFailure` preserves ordinary Rust mutation and the
   entered revision, discards the unified request batch, and records the exact action/target
   diagnostic. It does not promise rollback.
3. Runtime poison or recovery-required failure is never converted into an author failure. Before
   outcome acceptance it leaves requests unapplied; during accumulator drain it preserves the first
   fault and never claims to roll back requests already applied.

`UpdateCx` remains placement-agnostic in capability: even when its Resource resolution is seeded by
an admitted Window invocation, it exposes no placement identity or Window-semantic requests. Only a
placement-owned UI invocation can return a Window-semantic outcome. Stateless handlers use the same
receiving protocol without gaining persistent component state.

`RenderOnce` has no independent owner and gains no hidden listener identity. It may receive an
explicit Entity or use a specialized stateless handler that grants no persistent component state.
The handler's Window membership and execution origin remain separate: a root-only component uses
an explicitly admitted runtime-root origin, while a `RenderOnce` nested in a `View` inherits the
exact enclosing render attempt's Entity origin. The detached candidate revalidates that provenance
before publication; a component without a provable author origin fails closed rather than being
silently attributed to the runtime root. Task and Subscription callbacks keep App-scope Resource
resolution, but their re-entry preserves the registration execution origin.

### Controlled single-line text is a receiving protocol

An ordinary controlled field receives an owned value and a View listener. Its Entity owns the
authoritative committed String; the UI kernel owns its working buffer, caret, selection and
composition. The focused authoring API fixes the listener to
`Listener<TextEdit, Result<(), ActionFailure>>`. `TextEdit` contains exact previous committed
bytes as `Arc<str>` and proposed committed bytes as String. It carries no context, Model,
callback, resource handle or preedit payload. The listener uses the existing exact receiving-site,
Entity, epoch, placement, Window and publication admission; it is not a new control-plane noun.
A RenderOnce component may forward an enclosing View's listener without gaining independent
persistent state or a new general context.

The kernel prepares text, selection, composition and deduplication changes as private owned data
before invoking the receiver. A changed committed buffer invokes it once, using the latest
accepted working buffer as previous bytes even when several inputs precede republication.
Navigation and preedit-only changes do not invoke a committed-value listener. Successful fresh
post-invocation admission accepts the exact proposal; staged kernel changes, their effects and
their invalidation are installed/emitted only after acceptance. Refusal or panic does not install
that proposal or its effects. The existing non-rollback rule still applies to Entity mutations
already performed by author code: an entered Entity update advances its revision and invalidates
its placements even on refusal or panic, independently of kernel proposal acceptance. An author
failure is distinct from runtime poison/recovery and cannot be reported as a successful edit or
silently retried as a different proposal.

Authors compare previous bytes when coordinating a programmatic replacement and acknowledge
the proposed bytes rather than silently normalizing them under the same acceptance. The kernel
does not inspect arbitrary View fields to prove that an author assigned a String. A later
different controlled value follows ADR 0344's explicit external-replacement disposition.
Same-publication stale props never overwrite an accepted working buffer. An equal-value echo
does not reset caret, composition or deduplication. Equal-byte ABA is equivalent for this value
protocol; an explicit same-byte reset operation requires a separate contract.

A writable controlled field requires a valid typed receiver before publication. Read-only
selection/query behavior may omit one. Keyboard, IME commit, command, clipboard, accessibility
and platform replacement paths share the receiving boundary for committed mutations; an
unsupported entry fails closed instead of falling back to Model or Region callback state.
Ordinary same-epoch continuation and resource/route custody are owned by ADRs 0342 and 0344.
Portable input proofs do not establish native OS text-client or IME integration.

### State ownership replaces Model-shaped access

Identity-local state is a View field; independently shared state is an Entity; ambient/service
state is a scoped Resource; creation occurs during owner initialization or through
`UpdateCx::try_new_entity`. No differently named unscoped store replaces Model or raw globals.

### Focus, pointer, drag, and text are named protocols

Focus contexts expose typed request/move/clear/restore operations, never a mutable focus tree.
Pointer contexts expose normalized coordinates, target bounds, capture/release, cursor, precise
focus suppression, named invalidation, and semantic drag initiation. They do not expose raw default
actions, generic prevent-default, raw invalidation, or mutable hit-test state.

Drag contexts use immutable code-free snapshots and named begin/move/activate/cancel/finish
transitions. Application payload state is Entity-owned and referenced only by stable identity. Raw
OS/browser drag objects and generic typed payloads never enter retained drag state.

Availability and text-query contexts have no mutation or request accumulator. They cannot update,
notify, redraw, schedule, use clipboard, dispatch, focus, capture, drag, or reach platform/runtime
objects. `TextInputEditCx` is mutable only through the advertised text target and narrow UTF/text,
selection, marked-text, and composition protocol.

### Retain HandlerId, never callback or pending typed payload

Retained UI stores `HandlerId` plus sealed route/kind/signature/target metadata. Executable code
exists only in the counted runtime registry. Registry presence is not activation: preparation creates
an inactive segment and the current `WindowPublicationId` owns immutable membership.

Invocation validates the typed protocol before payload interpretation, owns its payload/result only
for the synchronous call, and destroys both before the lease closes. Typed application actions do
not enter a pending `Box<dyn Any>` TTL store. Work requiring asynchronous or cross-process delivery
defines a versioned code-free DTO instead.

No migration carrier may hold callback-or-ID alternatives. There is one dispatch doctrine.

### Contexts cannot detach

Contexts cannot be captured by Tasks, Subscriptions, timers, platform completions, or deferred
callbacks. Asynchronous work starts through owner-bound `UpdateCx` and captures explicit Entity/
Resource handles plus code-free inputs. Contexts expose no arbitrary handler invocation or queue
push that bypasses route, kind, signature, reentrancy, or origin validation.

### Unapproved capabilities stay absent

No concrete UI context directly grants Entity/Resource allocation, Resource mutation, detached
work, Extension lifecycle, Window/Workspace ownership, arbitrary cross-Window mutation,
filesystem/network/process/platform/renderer/GPU access, mutable retained mechanisms, or retained
user-defined type erasure.

Adding authority requires an ADR amendment, authority-matrix update, compile-fail evidence for every
narrower context, and owner/epoch plus code-free analysis.

### Singular crate ownership and atomic migration

- `fret-core` owns portable IDs, values, snapshots, and results.
- `fret-runtime` owns Application, Entity/Resource transactions, HandlerId registry, validation,
  carrier accounting, and origin processing.
- `fret-ui` owns concrete contexts, listener lowering, kind mapping, and dispatch wiring.
- hosts normalize events and fulfill portable services; they implement no action capabilities.
- `fret` may curate re-exports but owns no second context or dispatcher.

The handler-context and retained-callback migrations land as one unpublished breaking change:
registry invocation, typed accumulator, contexts, inactive Window installation, retained HandlerId
products, View listener migration, Entity/Resource state ownership, and removal of host traits,
pending typed payloads, and callback fallbacks. No supported mixed mode or compatibility crate is
allowed.

## Relationship to Other ADRs

This ADR amends ADR 0334 with Entity-bound listeners and specialized contexts; ADR 0336 with the
UI-specific HandlerId/signature/invocation boundary; and ADR 0338 with runtime/UI/host ownership.
ADR 0340 uses the same validated boundary for accessibility. ADR 0344 makes handler registration
inactive until atomic Window publication and ties successful updates to placement invalidation.

## GPUI Comparison

Fret adopts GPUI's concise `|view, event, cx|` authoring. It deliberately keeps narrower concrete
authority, read-only query contexts, retained HandlerIds instead of callbacks, and owner/epoch/
signature/publication validation before context construction.

## Consequences

### Positive

- Stateful callbacks are concise without manual weak-Entity boilerplate.
- Handler signatures expose authority.
- Read-only queries cannot mutate or emit effects.
- Native, web, accessibility, and ecosystem components share one dispatcher.
- Retained UI remains code-free.

### Costs

- Callback fields and call sites require coordinated breaking migration.
- Common methods repeat across contexts.
- Typed registry invocation and semantic output plumbing add runtime machinery.
- Fake-host tests must become dispatcher/context fixtures.
- Convenience pressure must not widen contexts casually.

## Rejected Alternatives

- **Keep narrowed host traits:** still permits downstream invariant implementations and future
  Application/Model escape.
- **Use one universal `UiCx`:** gives every handler every capability and makes read-only behavior a
  convention.
- **Expose mutable `Application`:** defeats capability review and host isolation.
- **Deref contexts to a common base:** hides authority through method resolution.
- **Retain callbacks behind `Arc`:** preserves executable code, vtables, and old-epoch drop glue.
- **Use callback-or-ID or pending typed TTL storage:** creates dual dispatch and retained typed code.
- **Require manual WeakEntity capture:** repeats known ownership and worsens ordinary ergonomics.
- **Put Window authority on `UpdateCx`:** gives placement-agnostic Task/Subscription callbacks an
  arbitrary or ambiguous Window.
- **Force activation listeners to return `()`:** makes state mutation compose poorly with command,
  focus, close, and diagnosable author outcomes.
- **Teach `Box<dyn Error>` for action failures:** erases the failure contract and may retain
  unclassified author values beyond the synchronous invocation.

## Risks and Mitigations

| Risk | Mitigation |
| --- | --- |
| Contexts accrete broad authority. | Require concrete inherent APIs, compile-fail matrices, and ADR review for additions. |
| Site association crosses same-kind callbacks. | Join pending handlers and advertisements by exact candidate-local site and reject all mismatches. |
| Panic leaves Entity access poisoned. | Restore runtime invariants, advance one entered-update revision, discard output, then resume panic. |
| Callback code remains in a retained corner. | Gate the complete retained graph for HandlerId plus sealed metadata only. |
| Query contexts mutate indirectly. | Give read-only contexts no accumulator or mutable handle and test zero side effects. |
| A semantic request targets a replacement placement. | Bind outcomes to exact publication membership and revalidate the whole bundle before emission. |
| Error handling is mistaken for mutation rollback. | Keep the entered revision and ordinary mutation, discard the unified pending request batch before acceptance, and diagnose the failure phase explicitly. |

## Required Evidence

Alignment requires reproducible evidence that:

1. Contexts cannot be constructed downstream, dereference to Application, reach Model/raw effects,
   escape their lifetime/thread, or use mutable methods from read-only contexts.
2. Registry tests reject stale owner/epoch/slot/target/route/kind/signature/publication membership,
   inactive, busy, and reentrant invocation before context construction.
3. Retained products contain only HandlerId and sealed metadata; callback code and pending typed
   payload stores reach zero.
4. `ViewCx::listener` compiles as `|view, event, cx|`, opens one checked update, forwards the
   receiving control's typed outcome, and handles stale/reentrant/panic cases exactly.
5. Reordered same-kind listeners and Subscription callbacks remain paired by exact site; duplicate,
   missing, and extra sites fail preparation.
6. A stateful activation mutates state and returns command plus focus requests through one
   `ActivateOutcome`; context-built and returned requests merge into one pending batch and apply only
   to the exact admitted publication/placement/target. Overlay dismissal uses the same whole-batch
   preflight: unsupported focus or a disabled command applies neither command provenance/effect nor
   focus, while a real post-acceptance drain fault preserves only the frozen command prefix.
7. Stale admission executes no callback; `ActionFailure` preserves mutation/revision while
   discarding both request sources; a conflicting merge becomes an author failure before acceptance;
   pre-acceptance runtime failure applies zero requests; drain-time failure preserves the applied
   prefix and first fault without rollback; no runtime recovery failure can be observed as an author
   error.
8. Direct Entity allocation is absent from action contexts, while an exact checked Entity update can
   allocate through `UpdateCx::try_new_entity`. A stateless listener updating an explicitly captured
   Entity resolves Resources from the admitted Window -> Workspace -> App chain without exposing raw
   scope authority; a View-nested stateless handler retains the exact enclosing Entity execution
   origin. Task and Subscription callbacks use App resolution and have no implicit Window request
   path, while preserving their registration execution origin on callback re-entry.
9. Availability and text-query paths prove zero mutation, notification, invalidation, request,
   focus, pointer, drag, and queue effects.
10. Pointer, drag, external drag, accessibility, command, and text/IME conformance share the same
   validation and typed outcome across native, web, and mock dispatchers.
11. External authoring probes use listeners or named concrete contexts without host adapters,
    mutable Application, manual self-reopen, `Box<dyn Error>`, or Model state.
