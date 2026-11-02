# ADR 0338: vNext Crate Topology and Render/Host Boundaries

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "partially-aligned",
  "vnext_contract_domains": [
    "crate-topology",
    "render-host-boundary"
  ],
  "supersedes": [
    "0016",
    "0037",
    "0052",
    "0074",
    "0090",
    "0092",
    "0105",
    "0110",
    "0111",
    "0154",
    "0308"
  ],
  "amends": [
    "0004",
    "0056",
    "0060",
    "0066",
    "0067",
    "0068",
    "0069",
    "0077",
    "0084",
    "0100",
    "0106",
    "0109",
    "0129",
    "0132",
    "0231",
    "0232",
    "0240",
    "0245",
    "0287",
    "0314",
    "0325",
    "0330"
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

Last amended: 2026-11-02

Decision owner: vNext package responsibilities, the shared Application lifecycle, backend-neutral
rendering, native/web host isolation, surface-target lifetime, presentation, accessibility ingress,
composition, and release topology.

Implementation status is maintained only in
[`IMPLEMENTATION_ALIGNMENT.md`](IMPLEMENTATION_ALIGNMENT.md). Execution state belongs to the
[active plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) and
[workstream](../workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json).

## Context

Fret accumulated app, UI integration, render facade/core, platform, runner, launch, bootstrap,
framework, and UI-kit crates with overlapping ownership. The graph remained coupled to concrete
wgpu and host details while making composition and target lifetime implicit. More crates did not
produce interchangeable backends or a provable Window/Canvas-to-surface teardown protocol.

vNext keeps a crate only for an independently testable responsibility, target/heavy-dependency
isolation, external reuse boundary, or release contract. Pure forwarding, duplicated application
ownership, and old/new bridge packages are removed.

## Decision

### One owner per hard responsibility

The permanent `fret-docking/extension-contract` profile contains only stable runtime/core support
and serializable panel metadata; its current UI modules and extra dependencies require explicit
temporary `legacy-runtime`, deleted by U21. Defaults select neither, and the unused `ui` alias is
removed. The standalone compiled normal/build graph and ordinary View observation are separate
from archive-index resolution: disabled optional legacy dependencies still appear in package
metadata. The runtime Model owner is a separate U15a source-compilation boundary; a clean package
dependency tree alone does not certify its absence. U24a must prove
the actual archives and independent journey before this profile becomes an admitted release root.

During the unpublished source transition, runtime's default-off `legacy-model` selector gates
only the existing Model module/exports, Application's legacy storage/accessors and Model-specific inbox
method. Existing legacy owners select it explicitly; runtime-only and Extension-contract consumers
do not. The ordinary `fret` facade exposes no selector or forwarding API for it. No store, runtime,
type alias or replacement wrapper is introduced, and the no-Model contract is unchanged: independent
compiled profiles must omit the module, not merely hide its imports. With the selector active,
the original live Model count remains a real epoch blocker. U9b/U23 remove this migration selector
and implementation before publication; it is not a supported release compatibility profile.

| Responsibility | vNext owner |
| --- | --- |
| Stable IDs, geometry, input, Window, semantics, and scene values | `fret-core` |
| Portable event, wake, clipboard, IME, target, and service ports | `fret-platform` |
| Application lifecycle, scopes, Resources, Extensions, epochs, handlers, Tasks, Subscriptions, and commands | `fret-runtime` |
| View/RenderOnce lowering, UI mechanisms, contexts, dispatch, and accessibility convergence | `fret-ui` |
| Backend-neutral frame, renderer, resource, target, and presentation contracts | `fret-render` |
| Concrete wgpu device, surface, resource, pipeline, upload, and presentation implementation | `fret-render-wgpu` |
| Winit loop, OS Window targets, native services, and supervisor ports | `fret-host-winit` |
| Browser loop, Canvas targets, DOM/ARIA mirror, browser services, and reload | `fret-host-web` |
| Subsecond `PatchEngine` adapter only | `fret-live-subsecond` |
| Pure interaction state machines | `fret-ui-headless` |
| Design-system-neutral primitives | `fret-ui-primitives` |
| Recipe/domain policy | Focused ecosystem crates |
| Optional runtime diagnostics | Focused diagnostics crates |
| Ordinary app composition, defaults, and target/backend selection | `fret` |

Fonts, i18n, assets, icons, AccessKit mapping, query, DND, docking, and domain ecosystems remain
separate only when they own a real data, service, policy, reuse, or target boundary. Crate count is
not optimized independently of ownership.

The final workspace contains only the responsibility owners above. Transitional application,
UI-bridge, framework, launch, renderer-core, platform/runner, bootstrap, and UI-kit aggregate
packages receive no vNext forwarding or tombstone release.

`fret-runtime` owns application and handler validation. `fret-ui` owns concrete handler contexts
and dispatch after validation. Hosts forward normalized code-free events and service outcomes; no
host exposes mutable `Application` or implements an action capability trait.

### One public Application lifecycle

`fret-runtime` owns one host-neutral startup/root/Window lifecycle state machine. `fret` owns the
sole ordinary public application specification and composes that state machine with testing, native,
or web ports; it does not own another lifecycle. The same author-owned specification drives
`fret::testing::TestApp`, native startup, and web startup. These environments replace only scheduler,
clock, platform services, surface-target, and renderer ports; they do not construct a second runtime,
use a target-specific root trait, or change Entity/Resource/Extension semantics.

The public lifecycle performs these stages in order:

1. create the private runtime Application and install validated default/author Extensions;
2. acquire one Application-wide UI publication authority and lifetime anchor that enroll every
   Window and outlive all external UI products;
3. invoke the author root factory through a bounded startup context and accept initial Window specs
   containing unowned root values;
4. allocate each stateful initial root inside the lifecycle, open its logical Window, and establish
   the Resource scope and platform target;
5. publish the root and, on replacement, activate placement-owned sources only after the exact
   old-product retirement proof required by ADR 0344;
6. drive events, runtime fixed points, rendering, and presentation, and emit a structured
   `RecoveryRequired` handoff when an irreversible operational boundary fails;
7. close each Window by fencing ingress, retiring UI products and scopes, releasing the renderer
   binding, and awaiting the exact host target acknowledgement; and
8. after every Window product is gone, release the singleton UI authority/anchor, cancel and
   quiesce remaining owner-bound work, uninstall Extensions, and destroy runtime accounting last.

Application authors do not name or receive `Application`, `ScopeKey`, `ScopeId`, `WindowUiRuntime`,
`WindowUiAuthority`, `ApplicationLifetimeAnchor`, publication/placement IDs, retirement
request/proof typestates, host, renderer, `SurfaceTargetLease`, release tickets/acknowledgements, raw
`Effect`, dispatcher, or owner/epoch types. Root creation, opening another Window, closing a Window
or Dialog, and final shutdown use focused facade operations and structured results. Ordinary
inherent methods on Entity-owned values never require raw Application access.

The focused `fret::extension::Controller<'_>` is a bounded capability borrowed from this same
lifecycle owner, not a second application or Extension state machine. It erases the host port type,
has no public constructor, and cannot be stored in a View, `UpdateCx`, `ComponentCx`, or Extension
session. Its move-only pending identity contains no runtime reference or scheduler authority. Test,
native, and web adapters may issue the same bounded borrow from their shared lifecycle integration
context; they do not implement separate controller backends or duplicate transaction progress.

One root factory may return one or more startup Window specs. A stateful spec carries an unowned
`V: View`; the lifecycle performs the initial Entity allocation under the submitting lifetime domain
before publication. The ordinary app root resolves to the Application domain; an Extension-owned
Window spec remains under that exact Extension session. This is a single-use root intake, not a
general allocation context or an Application escape, and it returns the unowned spec/value if
allocation or Window preparation is rejected with no owner/census residue. After startup,
`UpdateCx::try_new_entity` remains the sole ordinary dynamic Entity allocator. A stateless Window
spec may carry another accepted owned `IntoElement` root through the same publication path.

A finite startup set may contain different concrete `View` types, but heterogeneity does not create
another runtime, a universal erased root Entity, or one committing batch per type. Each `V` is
allocated and lowered through its real `Entity<V>` first. Only after typed initial-root lowering may
the owner integration flatten the sealed handle family into the existing root-neutral atomic batch.
The complete set still consumes one lifecycle authorization, one source admission set, and one
zero-or-all head commit; clean rejection reclaims every exact typed value in input order. Runtime/UI
may use a sealed recursive family internally, but ADR 0338 does not freeze that representation as
ordinary author syntax. U15a owns the sole public application-spec and tuple/arity spelling.

The initial stateful root commit consumes a runtime-issued, move-only proof minted only by the
dedicated initial-root lowering path. The proof binds the exact Application, logical Window, first
publication, root Entity, and designated root placement. A raw placement ID, a sibling placement,
or an ordinary lowering path cannot authenticate the lifecycle commit.

Opening, closing, or tearing out a Window preserves the distinction among logical Window identity,
Resource scope, placement/publication identity, host target, and renderer binding. Multi-window
shutdown is descendants-first and cannot report success until every exact UI retirement and target
release reaches a terminal result.

Lifecycle results distinguish reversible pre-commit failure, a normal `Closing`/`Quiescing` pending
state, a committed publication that emits `RecoveryRequired`, target quarantine/release failure, and
final shutdown failure. Pending is not failure: the host scheduler continues the same operation
until it completes or reaches its deadline, and a different close/shutdown request cannot replace
it. A pre-commit root or Window failure exposes no partial Window. Timeout, accounting fault,
destructor failure, or another failure after publication, owner close, external activation, or
target release begins never claims rollback. The lifecycle state machine does not select a restart
or reload and does not own recovery safe points, checkpoints, or first-fault arbitration. U10a's
runtime recovery coordinator consumes `RecoveryRequired` during normal operation and alone selects
the typed supervised-native-restart or deterministic-web-reload outcome. During an explicit final
user exit, the lifecycle reports an exit failure and completes best-effort teardown without handing
the closed application back for relaunch. `TestApp` observes the same typed states and may inject the
same failures without accessing private runtime internals.

Any value retained across a pending lifecycle operation is a runtime-defined, move-only, code-free
token or fixed code-free failure datum. A host adapter cannot substitute an associated callback,
trait object, error object, or author-owned Drop payload for that retained state. The host target
itself remains under the explicit release/quarantine protocol: a release error preserves the exact
target for retry, while a release panic has unknown external disposition and is never retried or
automatically destroyed.

Startup Window specs are app-scope declarations accepted before any publication and cannot carry
placement effects. After startup, placement-aware command, focus, Dialog, and Window requests enter
through ADR 0341's typed UI outcomes and name the exact admitted publication membership. `UpdateCx`,
Task callbacks, and Subscription callbacks remain placement-agnostic and cannot choose an implicit
Window. Hosts consume validated code-free requests; authors do not push raw effects.

```mermaid
flowchart LR
    S[Author application/root specification] --> L[One fret lifecycle state machine]
    L --> R[Private runtime Application]
    L --> A[One UI authority + lifetime anchor]
    A --> W[Window scope + atomic UI publication]
    W --> P[Platform and renderer ports]
    T[TestApp ports] --> L
    N[Native ports] --> L
    B[Web ports] --> L
    P --> C[Exact retirement, release ack, and shutdown]
```

### Backend-neutral render contract

`fret-render` owns code-free renderer capabilities, negotiated features, frame/scene consumption,
resource/service ports, `SurfaceTargetId`, target lifecycle, `SurfaceTargetLease`, metrics,
presentation, release tickets/acknowledgements, and device-loss/rebind outcomes. A mock renderer can
implement the whole contract.

It does not depend on or expose wgpu, winit, web APIs, platform SDK types, Subsecond, component
recipes, or diagnostics policy. `fret-render-core` is deleted rather than retained as a second
contract.

`fret-render-wgpu` exclusively owns concrete wgpu instances, adapters, devices, queues, surfaces,
resources, atlases, pipelines, uploads, interop, present calls, and loss recovery. It depends on no
Window toolkit and owns no OS Window, Canvas, event loop, DOM node, or application runtime.

### Host owns the real target

The native host owns each real Window; the web host owns each Canvas and adjacent browser
integration. The renderer receives an opaque `SurfaceTargetLease` that retains the host target and
permits raw-handle borrowing only inside a target-thread callback. It never receives an owned raw
handle, `'static` reference, cloneable platform target, or target lifecycle authority.

The host retains the target until the exact renderer binding is released and acknowledged.

### Four independent coordinates

| Coordinate | Meaning | Advances when |
| --- | --- | --- |
| `SurfaceTargetId` | Stable logical Window/Canvas identity | A new logical target is created |
| Target generation | ABA guard for the host object | The target object is recreated/replaced |
| Binding generation | One renderer surface/device binding | Bind, rebind, release, or device-loss recovery |
| Metrics revision | Ordered size/scale/color/visibility state | Metrics change without target replacement |

Every create, borrow, resize, reconfigure, present, release, and acknowledgement names the
coordinates it consumes. Stale target/binding generations fail closed. Old metrics are ignored;
new metrics apply in order or request requery. These coordinates are never collapsed.

### Target-thread token

Raw handle access and target mutation require a host-private `TargetThreadToken` that is
non-constructible, `!Send`, `!Sync`, and valid only for the callback and coordinates that created
it. Borrowed handles cannot escape, become durable pointers, or move to workers. Renderer command
queues may be thread-safe after binding; target lifecycle remains on the event-loop/browser thread.

### Exact release and quarantine

```mermaid
sequenceDiagram
    participant H as Host
    participant R as Renderer
    H->>H: Quarantine presentation
    H->>R: ReleaseTicket(target, target gen, binding gen)
    R->>R: Stop submissions and settle/abandon present
    R->>R: Destroy concrete surface binding
    R-->>H: Exact ReleaseAck
    H->>H: Validate once, then drop/recreate target
```

Dropping a Rust lease is not acknowledgement. Duplicate, missing, late, wrong-target, or
wrong-generation acknowledgement cannot release a newer target.

Release has a bounded deadline. Timeout quarantines target and binding, records exact diagnostics,
stops presentation and raw-handle access, and requests native supervised restart or deterministic
web reload. It never authorizes force-dropping a target whose raw handle may still be in use. The
process/page teardown is the final safety boundary.

Renderer resource-service lifetime is independent of surface release acknowledgement.
`RenderBackend::services` must keep the same resource namespace available for releasing references
acquired by its UI products until those products have been disposed, including while surface
release is pending and across rebind. The host lends that exact backend's services to the UI owner;
one Window's renderer cannot discharge another renderer's references. Surface acknowledgement
certifies only that binding's surface/raw-handle use has ended, not that UI resource references
were balanced. Rebind or renderer cache reset must not substitute for explicit reference release.
ADR 0345 specifies post-handoff resource cleanup before code-retention proof and activation;
ambiguous cleanup panic uses forward recovery without ordinary retry or a successful disposal claim.

### Device loss and rebind

Exact drawable occlusion is a normal render-only deferral, not generic Transient failure. A
backend's render-specific disposition defaults to its ordinary failure classification; wgpu may
return Occluded only for its explicit acquire-Occluded result after existing health classification.
Timeout, Validation, Other and ordinary Transient retain failure/recovery; rebind and reported
device-loss priority remain unchanged. The deferred attempt owns no prepared frame, presentation
ticket or Present activity and records no presentation success. Native skips Present while still
servicing completions, the safe point and close; sticky recovery is never downgraded by the tag.

The current native lifecycle frame owner parks acquisition after explicit Occluded. One real
positive visibility observation permits one probe; timers, input, dirty UI and self-redraw do not
create permits. Installing retains only the latest exact code-free visibility fact and hands it
over at the first exact non-close/destroy Open event after authenticated acceptance, before
dispatch or frame driving. The existing initial probe plus one saved real Installing
false can make at most two attempts without another positive signal; exhaustion waits rather than
polling acquisition. True revokes an unused observation. Closing, destruction and authorized
binding replacement clear the exact state. This does not promise drawable liveness without a
signal or prove the cause of historical collapsed errors; existing first-frame deadlines remain.

Device or surface loss invalidates the binding generation, not necessarily the logical target. The
renderer requests rebind of the same target, host target recreation, or quarantine/restart. Rebind
uses a fresh target-thread borrow; old raw handles are never reused. GPU resource recovery is
renderer-owned, while target lifetime and metrics remain host-owned.

Normal-work admission checks the concrete backend before input dispatch, republication preparation,
layout/paint, rendering and presentation can use GPU-dependent services. A reported Device loss
is fatal and enters the existing binding quarantine plus native restart/web reload handoff; it
must not be retried as a surface-only rebind on the same lost Device. Reversible publication/input
rejection remains distinct from this sticky recovery disposition. A pending presentation is
authenticated and checked while the coordinator still owns its prepared frame, surface and lease.
Fatal surface-creation failure also retains its lease in quarantine; it cannot return a lease that
the host may abort while a backend-retained surface still uses the target. Nonfatal pre-present
health rejection consumes the exact pending frame through the existing discard protocol before
returning the original error, so later frames or exact release/rebind are not stranded.

One callback registered when requesting a Device publishes a monotonic, shared loss observation;
context clones sharing that Device share the observation without replacing its callback. Callback
code owns no UI/lifecycle/target/Device handle. Device/Queue admission authenticates the original
shared owning allocations; registry-local raw-handle equality is not a global identity proof.
The observation says only whether loss has been
reported at the checked boundary: nonblocking polling and an empty observation cannot guarantee
physical health or eliminate a concurrent fault. An explicit Device destruction test must drain
known startup work and observe the real callback with a bounded deadline before testing the next
admission. Intentional destruction is not evidence of an uncontrolled physical driver reset.

Checks stop normal preparation/upload/submission, while the original resource-service namespace
remains available for explicit disposal. Fatal quarantine never fabricates a release acknowledgment
or a zero live set. A retained process-boundary outcome is valid when cleanup cannot certify exact
release. Native EXIT alone is not proof that a supervisor restarted a replacement child. This
contract selects the existing recovery owner; it adds no in-process Device/Renderer rebuild owner.
Initial CPU authoring/commit uses a required hidden lifecycle-port admission check for the exact
prepared target. The runtime first checks after target transfer and before scope/root allocation,
then checks every staged member again before invoking the batch publication continuation. A known
failure on any member rejects the whole continuation; heterogeneous static and homogeneous batches
share this boundary. No UI-service borrow or publication ID is needed for this health query.
Fatal admission requests the existing sticky startup recovery reason and retains the original
target/lease under the same lifecycle; the typed startup error preserves its exact member and port
code even if cleanup also fails. An early fatal target has a terminal admission-failed disposition,
so ordinary release retry cannot poll it forever or report it released. Final exit cleans unrelated
siblings, then returns the existing retained process-boundary outcome with that original target
still owned; no logical Window or blocked-Window count is fabricated for an unallocated target.
Reversible failures use the existing acknowledged rollback, while
unknown/panicking target operations remain retained without retry or fabricated release success.
This is a synchronous admission boundary, not an atomic guarantee against loss reported after the
last check. A later first-frame rejection alone is not proof of initial-publication fencing.

Surface-compatible bootstrap may create the first surface before the asynchronous Device request
finishes. Its prepared surface and exact target/binding coordinates are one-shot intake custody:
a mismatched first bind preserves both for the rightful caller, while successful consumption
clears both before later bindings. The old bootstrap coordinate guard cannot reject a fresh
binding generation after its surface has been consumed. Every later surface still requires the
coordinator's current lease and a fresh target-thread borrow; consuming bootstrap metadata grants
no permission to reuse old raw handles, bypass release acknowledgment, or change resource services.

### Focused native host

The private native initial-batch seam accepts the already-prepared Application lifecycle, a
bounded family of one through eight target descriptions, and one generic one-shot continuation
owned by composition. Only composition interprets the application specification and concrete
root family. The continuation borrows exact per-member native bindings and metrics, then uses
the existing runtime/UI static-batch protocol and its single publication authorization. No
native root trait, erased root family, or second Application is introduced.

Native installation retains each member's authentic installed receipt behind an all-targets
barrier. A ready member stays pending until the complete initial batch commits; each member then
polls its own receipt exactly once before the event loop opens/redraws it. Typed terminal startup
results, including rejected or recovered values, remain owned until composition takes them.
Failure before invocation returns the uncalled continuation instead. Installed targets require
exact release or quarantine even when publication rejects cleanly. This capability alone does
not establish complete native final-exit, execution-port, or supervised-recovery integration.

The focused native composition exposes the same public `Spec::run` under the existing desktop
feature. It consumes the actual shared Spec preparation and the initial-target seam above; it
does not call the old aggregate View runner. The host owns EventLoop construction, the consuming
Window owner, and revocable cross-thread notification. The existing executor owner supplies one
bounded main/deadline Dispatcher shared with the native probe. Main work consumes the wake bit
before polling runtime results, and the wait decision includes the existing runtime ledger's
deadline as well as the main queue's deadline. Actual async progress requests admitted Window
redraws. Renderer release remains poll-driven through terminal cleanup, even when runtime repoll
information is idle.

The last initial Window close latches explicit final exit before pending retirement can fail.
Operational faults instead consume the same lifecycle's recovery coordinator and return its
original native handoff. That handoff is not proof of a replacement child. Public failure results
preserve the original Spec, concrete Window family or authenticated recovery positions. When
native custody extraction or terminal execution drainage cannot finish, an opaque shutdown
receipt retains the original connected native/final-exit/recovery owner and execution support;
dropping this receipt cannot certify release or run unresolved destructors as rollback. Finite
startup and cleanup limits are absolute and apply at returning poll boundaries. This composition
does not by itself complete native service/default supply, actual OS/GPU or packaged journeys,
supervisor execution, or deletion of the old default desktop dependency closure.

After the entire initial family commits, the same hidden owner may queue additional native
Window descriptions. The lifetime family remains bounded to eight distinct platform IDs, including
closed entries; stopping/recovery and duplicate IDs reject the original request intact. This does
not reopen the initial all-targets barrier. Each new target uses the existing bootstrap, pending
registry and authentic installed receipt. A lexical one-shot concrete-root continuation stays with
composition while bootstrap is pending and returns its complete typed result directly to that caller;
it cannot replace the initial startup result or be stored as a host callback. Only the exact runtime
Window and its original receipt admit the new member for ordinary dispatch. Closing an installed
but unaccepted member follows existing startup-failure cleanup, with no invented release proof.

Hidden owner diagnostics may select owned code-free element data by exact publication ID; that
selection is not current-head or execution authority. The existing native owner authenticates the
accepted live target binding and Window, checks its current lifecycle head, observes that same
port's product and rechecks head/window/scope before returning it. Missing, stale, closing and
recovery-fenced observations remain unavailable. An actual occupied-record count is separate from
explicit full tree/record consistency inspection; neither grants App/UI authority or proves
physical allocation continuity, complete live memory or rendering completion.

The host authenticates publication disposition against the same lifecycle's actual poststate;
callback projection, a recovery-fenced missing lookup, or absence from quarantine cannot certify
target release. A consuming handler transfers the same lifecycle and its pending bootstrap/error
custody into the typed terminal slot before field destruction. Composition can take that owner for
the existing consuming teardown; an abandoned slot's retention is not a recoverable handback.
Extracting the bare lifecycle refuses while the original native pending-target registry is nonempty;
runtime-owned Windows and quarantines remain available to their existing consuming protocols. The
returned native owner retains its restricted cleanup handle and may poll an unpublished target only
against its original installed identity. A missing registry entry is not a release proof. Closing a
never-bound target terminally closes its actual target owner without inventing an acknowledgement;
that owner cannot later issue another lease or target-thread borrow. Active or pending bindings still
require their exact renderer release acknowledgement, and ordinary Rebind retains its target.
The deterministic native port counts release opportunities per exact target. Polling a sibling does
not spend another target's configured grace budget; registry transfer, rebind, retirement and terminal
handback preserve the same target's monotonic counter. These poll ticks are not wall-clock time and
do not establish the still-required host deadline/wake scheduler.
A retained release-start ticket is subject to that same budget even while an exact prepared
presentation blocks backend start. Coordinator start authenticates current coordinates and applied
metrics before timeout authority; an expired foreign or stale-metrics ticket cannot quarantine the
current binding. The native driver's ordinary release poll retries the original ticket at the
same target tick, treats only PresentationPending as retryable, and surfaces terminal start errors
through existing recovery. Expiration retains surface, prepared frame and target lease without an
acknowledgement. Deadline refresh, forced target Drop and a second public retry lane are absent.
Already-issued queued members cancel with their exact bindings after a clean startup failure while
started siblings drain. Closing one member during normal pending rebind records its close intent
and resumes the same release/rebind before closing, leaving other members admitted. Actual failures
still enter the runtime's existing sticky recovery policy.

`fret-host-winit` owns winit translation/thread affinity; OS Window creation and target leases;
resize/scale/lifecycle; native clipboard, file, cursor, IME, timer, wake, and origin-tagged
completion adapters; fixed-point/frame ordering; render-driver invocation; supervisor signalling;
and private code-free patch-byte ingress.

It may depend on portable/runtime/UI/render contracts, but cannot name or depend on wgpu, the wgpu
backend, Subsecond, diagnostics policy, or component recipes. It does not parse patch manifests or
call a patch engine. Runtime Workspace/Resource scopes are not host target identity.

### Focused web host

`fret-host-web` owns DOM event translation, RAF and browser services, Canvas lifecycle/metrics,
origin-tagged completions, DOM/ARIA mirror, browser focus and accessibility ingress, IME, and reload
signalling.

Portable semantics remain host-neutral data. The host maintains DOM nodes keyed by stable semantics
coordinates and removes stale nodes. Browser focus, accessibility actions, keyboard focus, and IME
converge on one UI-owned coordinator. The host translates and forwards; it neither owns role-to-key
policy nor a competing focus state machine. ADR 0340 defines the shared action request and
validation.

### Deterministic web reload

```text
complete build -> atomically publish artifacts -> request target/DOM teardown
-> await ReleaseAck or quarantine -> remove DOM/ARIA mirror
-> perform exactly one full runtime/page reload -> create a new CodeEpoch
```

A failed build leaves the current page running. Web never reports in-process patch preparation or
engine commit. Data-only Resource refresh remains independent.

### Composition and release wave

Only `fret` selects the default renderer, one target host, default Extensions/recipes, optional
diagnostics, and explicit native-live adapter. Advanced consumers may compose the same focused
ports directly. Hosts do not select renderers; renderers do not select targets; live-code adapters
do not select hosts; lower layers do not depend upward on `fret`.

Ordinary profiles exclude Subsecond and diagnostics unless requested. Portable/headless profiles
cannot acquire target/backend dependencies through defaults.

U24a's pre-publication experiment distinguishes Cargo's producer archive/lock preparation from a
journey's compiled normal/build profile. Explicit unchanged, current-version migration support
archives may be preparation inputs, including inactive optional dependencies; all real edges and
embedded locks remain intact. Every package required by the chosen archive/lock boundary needs
its actual archive and index record in the designated experimental source. These inputs claim
neither crates.io publication nor early-root/final-cohort admission. They cannot enter the UI-free
Extension's forbidden compiled graph or weaken its separate no-Model-source obligation. This
temporary preparation boundary does not relax U24b/U17's final support-closure rules below.

The package-disposition ledger is the sole owner of candidate V1 release roots and their evidence
state. An early root is admitted only after its packaged TestApp, native, Extension, or diagnostics
journey exists. Later web, recipe, docking, workspace, editor, diagnostics, or workbench roots may
be proposed only together with a named journey owner and cannot enter an admitted closure until that
evidence passes. Cargo metadata computes each admitted transitive support closure, so no second
handwritten package list may silently widen the wave. Final package validation performs one
ledger transition: it removes every unproven proposal, admits every remaining journey-backed root,
derives the exact support closure from Cargo metadata, and freezes both roots and closure before
release authority exists. The release unit may consume but not widen that frozen state.

All packages in that frozen closure enter vNext in one coherent `0.2.x` release wave with the same
wave ID and exact Fret-to-Fret dependency versions. A supported graph cannot mix 0.1, wave IDs, or
multiple versions. A defective immutable publication is repaired by a complete next-patch wave,
not partial version skew.

Until the coherent-wave release unit closes, the repository has no automated release or release-PR
workflow and no CI job receives registry publication credentials. `release-plz.toml` is a bounded
migration inventory during that interval, not authority to publish the transitional 0.1 package
graph. U17 restores release automation only together with the final package disposition, exact
internal dependency wave, resumable registry ledger, and registry-only consumer evidence.

## Supersession and Amendment

This ADR supersedes the package, platform, runner, bootstrap, component aggregate, host-generic,
and ownership decisions listed in metadata. ADRs 0334-0337 own authoring, Resource/Extension, code
lifetime, and patch policy.

ADR 0341 assigns concrete contexts/dispatch to `fret-ui`, validation to `fret-runtime`, and forbids
host action adapters. This ADR amends the listed renderer, UI-kit, docking, bootstrap, facade,
viewport, engine, headless, primitive, and recipe decisions by applying the package and target
boundaries above. Their behavior contracts remain accepted; references that assign ownership to
the `fret-ui-kit` aggregate are replaced by the focused owners in this ADR.

ADR 0345 amends the resource-service lifetime boundary above without changing surface-target
coordinates, release capabilities, or host ownership of the real target.

## Consequences

### Positive

- Every public crate has one explainable responsibility or isolation reason.
- Hosts accept mock or future renderers without importing backend APIs.
- Window/Canvas destruction and surface release are generational and testable.
- Concrete GPU ownership is isolated from event loops and targets.
- Browser accessibility, focus, actions, and IME converge explicitly.
- Ordinary authors learn one composition root.

### Costs

- Workspace, CI, scaffolds, docs, release graph, and consumers require coordinated migration.
- Target leases, four coordinates, tickets, tokens, and quarantine add protocol machinery.
- Timeout may retain a target until process/page teardown.
- Native and web hosts require complete replacement paths.
- Retained crates release together initially.

## Rejected Alternatives

- **Keep all crates and rename modules:** preserves duplicate ownership and forwarding without
  isolation value.
- **Let hosts own wgpu surfaces:** binds target lifecycle to one backend.
- **Let renderers own Window/Canvas:** couples event loops, accessibility, services, and GPU state.
- **Return owned or static raw handles:** permits use after target destruction.
- **Use one generation for target, binding, and metrics:** conflates ABA, GPU loss, and resize.
- **Force-drop after release timeout:** can invalidate a live raw handle.
- **Put Subsecond in the native host:** gives the host patch-policy ownership.
- **Publish compatibility tombstones:** creates a supported dual architecture.
- **Keep `FretApp -> BootstrapBuilder -> UiAppDriver`:** preserves three application owners and
  teaches internal startup sequencing instead of one lifecycle contract.
- **Give Test, native, and web separate root traits:** lets behavior and failure semantics drift by
  target and makes the test harness a false second runtime.
- **Acquire one UI publication authority per Window:** conflicts with the Application-wide singleton
  store and permits split accounting across Window products.
- **Require authors to preconstruct the initial root Entity:** no owner-bound update exists before
  startup and the workaround would expose raw Application allocation.
- **Expose raw Application or Window UI plumbing as an escape hatch:** defeats capability review and
  lets ordinary authors bypass atomic publication, retirement, and shutdown ordering.

## Risks and Mitigations

| Risk | Mitigation |
| --- | --- |
| Package consolidation creates a new aggregate. | Keep responsibility and forbidden-dependency gates per retained crate. |
| Release acknowledgement never arrives. | Quarantine, retain the target, and restart/reload at a real safety boundary. |
| Thread-affine handles escape. | Use a private non-transferable token and scoped borrow compile tests. |
| Host and renderer select each other implicitly. | Enforce dependency/source gates and compose defaults only in `fret`. |
| Exact-version release waves increase operational cost. | Automate complete-wave validation and republish all retained crates together initially. |
| Public startup hides a second lifecycle. | Run one shared state-transition suite through Test, native, and web port adapters. |
| Window effects escape their placement. | Accept them only from an exact ADR 0341 typed UI outcome and revalidate publication membership. |
| Shutdown reports success with live target or code. | Require exact UI retirement, owner quiescence, renderer release acknowledgement, and final accounting teardown. |

## Required Evidence

Alignment requires reproducible evidence that:

1. Every package has one machine-checked role and deleted package names reach zero across active
   manifests, source, features, CI, scaffolds, docs, and release configuration.
2. Portable crates and hosts exclude forbidden backend, platform, Subsecond, diagnostics-policy,
   and recipe dependencies.
3. A complete mock renderer implements `fret-render` with no GPU/platform dependency, and the wgpu
   backend has no winit dependency.
4. Thread-token and raw-handle tests prove the borrow cannot escape or cross threads.
5. Create, resize, metrics ordering, rebind, present, loss, release, stale/duplicate acknowledgement,
   deadline, quarantine, and restart/reload work over all four coordinates.
6. Real hidden native Window and browser Canvas tests prove target lifetime outlives surface use.
7. Native fixed-point/multi-window/IME/origin and browser RAF/Canvas/IME/DOM-ARIA/focus/action/reload
   conformance pass with injected renderers.
8. Source policy proves composition occurs only in `fret`, and an external registry-only consumer
   resolves one exact-version release wave without deleted packages.
9. Before the coherent-wave release unit, workflow source contains no registry credential or
   release command; the final release workflow is introduced atomically with its closure gates.
10. Test, native, and web consume one root/application specification and one lifecycle transition
    suite; platform variation is limited to injected scheduler, service, target, and renderer ports.
11. Ordinary compile fixtures cannot name Application, ScopeKey/ScopeId, WindowUiRuntime,
    WindowUiAuthority, the Application/UI lifetime anchor, publication/placement coordinates,
    retirement typestates, host, renderer, surface-target leases, release tickets/acknowledgements,
    raw Effect, dispatcher, bootstrap, runner, or owner/epoch plumbing.
12. Initial-root intake, Window creation, pre-commit publication, normal pending close, committed
    `RecoveryRequired` handoff, retirement, renderer release, and explicit final-exit failure produce
    distinct structured outcomes with no false rollback, relaunch-after-exit, or partially reported
    success.
13. TestApp and real native/web paths prove identical root creation, multi-window open/close, Window
    Resource resolution, atomic publication retirement, Extension/session shutdown, and final owner
    teardown semantics.
14. Placement-owned UI outcomes can update state and request command/focus/close together; a stale
    publication applies no request, and Task/Subscription callbacks cannot manufacture an implicit
    Window effect.
15. Startup accepts unowned stateful roots through a single-use lifecycle intake, returns the value
    on rejection without owner/census residue, and exposes no general allocation capability before
    the first `UpdateCx` exists.
16. Window close and runtime shutdown expose normal pending/quiescing states and resume the same
    operation to completion or deadline. A normal-operation `RecoveryRequired` handoff and failure
    during an explicit final exit are distinct; only U10a consumes the former, and the latter never
    relaunches after user-requested exit.
