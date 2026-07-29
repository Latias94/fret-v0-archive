# Fret vNext Architecture Refactor v1 - Milestones

Status: Active

Last updated: 2026-07-29

## M0 - Contract freeze (complete 2026-07-12)

Units: U1.

Exit when ADRs 0334-0338, current architecture truth, bidirectional supersession, plan
supersession, pinned-reference evidence, and the downstream Rust coherence matrix agree.

## M1 - Kernel ownership (complete 2026-07-14)

Units: U2-U6.

Exit when mechanism baselines are frozen and the runtime owns Entity identity, scoped Resources,
transactional Extensions, owner/epoch classification, and quiescent Task/Subscription lifecycles.

Current evidence: U2 through U6 are complete. The immutable manifests bind to foundation commit
`ed8bb2934c`, their dedicated binding commit is `357e06e29e`, and both first-introduction and
ordinary comparison paths pass. The formal native campaign from clean commit `a4364c4ef4` recorded
all 132 attempts as committed with zero censorship. `fret-runtime` now owns the concrete vNext
Application, generational Entity/Owner identity, checked CodeEpoch origins, handler and queue
fencing, core carrier census, and panic-aware descendants-first teardown. It also owns generational
App/Workspace/Window Resource scopes, stable declarations and weak slots, nearest observation and
targeted invalidation, caller-owned provision rejection, owner-attributed teardown, and code-free
schema migration mechanisms. U5 now adds inert manifests, typed ExtensionPoints, deterministic
staged contribution graphs, owner-attributed registry contributions, synchronous
replace/uninstall/cascade teardown, and sticky restart fencing. U6 adds generational owner-bound
Task, Subscription, TaskGroup, driver-exit, and platform-completion lifecycles; bounded quiescence
and restart outcomes; opaque executor drivers with unsafe process-lifetime Dispatcher/FutureSpawner
trust boundaries; and stale-result rejection across runtime, Tokio, wasm admission, Query, and
Mutation adapters. U10 still owns capability-bound safe points, old-epoch-zero proof, and patch
coordination rather than treating U6 quiescence alone as engine authorization.

## M2 - Authoring and retained execution

Units: U7-U9, U25, U10.

Exit when one concrete UI boundary and one authoring/lowering language are live, retained products
are code-free and scan-free, public tooling produces trustworthy patch candidates, and a fake
engine proves the runtime coordinator state machine.

U7 checkpoint (complete 2026-07-17): `fret-ui` now integrates directly with concrete
`fret_runtime::Application`; `UiHost` and equivalent catch-all host traits no longer propagate
through the UI graph; `UiTree`, `ElementContext`, widgets, retained/declarative paths, actions, and
accessibility convergence use the concrete boundary or narrower capabilities. All in-tree
consumers and scaffolds compile on that generation, portable profiles remain backend-free, and the
former integrated UI bridge package has no workspace path or consumer. The final U7 evidence is
11,963/11,963 workspace tests, 49 UI-boundary unit cases, one real downstream Cargo boundary
fixture, 72 legacy-surface transition/checkpoint cases, 998 protected mechanism tests, and 101
checked workspace package roles. The transition scanner replays the fixed U7 base and accepts only
bounded directional rewrites; its immutable callsite checkpoint is bound in a separate commit.
This is intentionally only the first M2 checkpoint: U8 still owns the sole authoring/lowering
language, U9 owns complete code-free retention, U25 owns patch manifests, and U10 owns safe-point
and patch coordination.

U8 partial checkpoint (2026-07-18): `fret-runtime` now owns generational View placements, render
attempts, publication IDs, one Window head, exact publication-scoped Entity/Resource dependency
products, render-pin lifetime, stale-coordinate filtering, and panic-isolated abort/retirement.
`fret-ui` adds the literal RenderOnce blanket, constrained direct output sinking, a supported
advanced parent namespace, Entity-backed View lowering, capability-scoped ViewCx and Resource-only
ComponentCx reads, explicit Fragment roots, detached tree/frame/state/scroll products, and shared
fail-closed single-/multi-Window shutdown. A composed parent/two-child UI journey now proves
cross-Window Entity identity, exact source occurrence retirement, Window Resource rebinding, and
last-strong release. Every placement now owns a generational child lifetime owner under its Entity;
the owner survives same-placement republication and closes on new candidate-owned placement abort,
omission/retirement, Window close, or final Entity release without affecting another Window
placement. Overlapping parent/child close roots merge, and the persisted UI-managed Window shutdown
transaction waits for exact placement retirement before Resource teardown. Owner-bound View
listeners install into an inactive runtime segment, become
reachable through immutable current-publication membership, derive their Window Resource scope
from runtime state, and retain only sealed binding metadata in the new UI activation map.
The runtime-internal Window Subscription path now uses exact `(placement, stable key)` declaration
identity and requires complete descriptor equality for source reuse; gates count-, payload-, and
aggregate-byte-bounded ingress through current-head membership and a
runtime-issued managed Subscription capability; reserves every executor driver slot before
post-commit activation; retains exclusive Application authority until activation and retirement
finish; abandons partial reservation batches without running an activator; commits cancellation
reachability before owner reaping; reuses, replaces, retires, reaps, and shutdown-fences exact
sources without scanning unrelated Window heads; and normalizes activation or reaper failures to a
sticky restart without rolling back the head.
Production-backed downstream fixtures lock the direct child, advanced parent, listener, facade
error/import, and composition surfaces. The final `fret-ui-primitives` owner now contributes real
`AspectRatio` and `VisuallyHidden` RenderOnce components without the legacy kit or context. This
does not close U8 or M2: remaining owned-work lanes and runner integration, the R29 scorecard,
U9 retention proof, U25 manifests, and U10 structural epoch coordination remain open. Complete
event ingress, publication products, and consumer/facade deletion remain under their later owning
units.

U8 typed Window source checkpoint (2026-07-19): ordinary Views now declare typed placement-local
sources with `ViewCx::subscribe`; lowering feeds the existing atomic Window publication transaction,
and delivery opens only the current View plus a runtime-derived Window-scoped `UpdateCx`. Source
descriptors include an exact Send/Local driver lane, and the runtime reserves a mixed batch in full
before any activator can register external callbacks. `fret-host-winit` maps real focus events into
a Send source; `fret-host-web` maps real document visibility changes into a Local source and owns
exact DOM listener removal. These are narrow U13/U19 tracers, not alternate hosts or a second event
system. Stable placement/key activation order is now proven under reversed input; unbound-Window
preflight and middle-activation failure clean every source that never started; the UI reports the
committed publication ID when post-commit activation requires restart. The production wasm Local
executor lane is target-compiled and linted, while browser execution remains unavailable without a
supported WebDriver. Complete source families and legacy event-path deletion remain assigned to
U9/U13/U19; complete publication products and consumer/facade migration remain assigned to
U9/U15/U16/U21/U22/U23 rather than being recast as extra U8 mechanism work.

U8 owned-work authoring design audit (2026-07-20): a candidate that returned a public handle plus a
raw setup ticket from `UpdateCx` was rejected before commit. It registered ownership but did not
atomically reserve and submit execution or deliver bounded typed completions/events back into the
owning Entity, so its compile-only fixture was a false-positive usability gate and was deleted.

U8 sendable Entity Task checkpoint (2026-07-21): `UpdateCx::task` now binds one dispatcher/spawner
pair only at the Application composition root, reserves executor admission and a fixed completion
permit before registering a carrier, stores typed output in the Task record, and publishes only a
code-free `(TaskId, CodeOrigin)` envelope. `CompletionPending` distinguishes driver exit from
callback delivery. A 1,024-entry fixed-point batch is fair to both deferred Busy-Entity work and
new arrivals; the 4,096-slot admission bound removes overflow bits and registry scans. Busy retry is
armed only by a successful boundary on that exact Entity, duplicate retry wakes coalesce, and the
tail wake observes live runnable/incoming state after callbacks. Terminal cancellation/quarantine
returns unused permits, and shutdown discards undelivered `CompletionPending` records. Cancellation
and owner close do not report pending output as terminal before runtime acknowledgement. Window
source activation receives the same Application dispatcher, so native/web source hubs no longer own
a second dispatcher.
Owner close, cancellation, stale identity, exact capacity/reuse, full-batch arrival wakeup,
Extension-close reopening, callback panic, output-drop thread, rejection, and no-late-port-install
compile cases are covered. The portable runtime slice is still partial:
native/web runner polling, local `!Send` Tasks, and imperative Subscriptions remain open.

U8 owned Task and Subscription checkpoint (2026-07-22): `UpdateCx::task_local` completes the
foreground `!Send` counterpart to the Send Task lane with the same reservation-before-publication,
bounded completion, owner acknowledgement, and fixed-point delivery contract. `UpdateCx::subscribe`
now starts Entity-owned typed sources through one shared sealed descriptor/activation/receiver/
receipt protocol used by both Entity and Window sources. Driver admission and a bounded per-source
inbox are reserved before code-bearing ownership becomes reachable; delivery revalidates exact
owner, epoch, Entity, Subscription, and route type, while Busy work is deferred without a registry
scan. Raw tickets, ingress, permits, dispatcher handles, and Application registration/invocation
remain internal, and lifecycle tests moved beside that internal mechanism instead of preserving a
public-looking integration-test surface. Native focus and web document visibility consume the same
shared protocol. Owner-driven placement close now reaps an otherwise-active Window source as soon
as its managed Subscription acknowledges, closes its inbox, and preserves an exact sibling source
even before the old Window publication is replaced.

This remains a partial U8 checkpoint. Native/web runners still need bounded fixed-point integration;
ordinary users still need a production-safe Entity Source family rather than implementing the
unsafe adapter protocol; the taught Task handle, Source schema/decoder contract, and source failure
diagnostics require one pre-freeze interface pass; and the executable R29 scorecard plus stateful-
child comparison are still absent. Complete event families, retained products, facade/consumer
cutover, and old-surface deletion remain owned by their later units.

U8 authoring-interface and async-boundary checkpoint (2026-07-22): this supersedes the preceding
current-status gaps without rewriting its historical mechanism evidence. `Task` is now the
non-generic lifecycle handle, so ordinary state can retain heterogeneous work in `Vec<Task>`.
`SourceCodec` makes a kind/schema pair name one canonical decoder, `fret::sources::byte_channel`
provides the first portable safe Entity Source, and live/retired Source failures retain bounded code-free diagnostics
without raw configuration or payloads. `Application::poll_async_work` reports a shared 1,024-callback
and eight-iteration bound to the host instead of issuing a hidden tail wake. A pinned AST scorecard
now compiles a `fret`-only corpus and compares stateless child, stateful child, and owned work with
adapted GPUI references; the corpus, raw evidence manifest, and zero-allowance policy are all
frozen in the checker. Multi-Window shutdown now preflights the full stable target set before any
scope enters Closing and continues structural cleanup after a destructor panic. U8 remains partial:
no production native/web runner consumes `AsyncWorkPoll`, complete source/event families and browser
execution remain later work, and the scorecard still needs native/web, first-hour, workspace,
data-table, and editor-binding journeys.

U8 production runner async checkpoint (2026-07-22): this supersedes only the runner-consumption gap
in the preceding checkpoint. A shared `AsyncWorkTurn` lets the current native and web launch runners
spend one `Application::poll_async_work` budget per event-loop turn opened by `new_events`.
`Yielded` requests one coalesced `EventLoopProxy::wake_up`; another drain inside the same effect fixed
point cannot poll again. Native retains the pending repoll and selects `ControlFlow::Poll` until a
later turn consumes it, covering Winit's documented best-effort Windows wake. A 1,025-Task regression
proves that 1,024 callbacks complete in the first boundary, the final callback waits for the next
turn, and no duplicate follow-up is requested. Web retains the same pending state, queues a redraw,
and selects `ControlFlow::Poll` so a same-batch proxy wake cannot strand the final callback. The async
lifecycle gate requires both target edges, their exact wake callback, and both target fallbacks; it
rejects conditional, misbound, or deferred calls, function-item aliases, and a second poll reference
owner in the runner tree.
U8 remains partial for complete source/event families, browser execution, and expansion of the
scorecard into final native/web and first-hour author journeys. The U13/U19 replacement hosts still
own final composition, registration fencing, and join tests.

The underlying owner lifecycle remains valid internal mechanism evidence. Independently, a released
placement plus final Entity release cannot revive direct, nested, or optional Resource dependencies,
and a composed cross-Window `ViewCx::subscribe` tear-out routes through each Window's fixed Resource
scope, retires only the source ingress/driver, and keeps the target binding live.

U8 render-failure ergonomics checkpoint (2026-07-19): `View::render` and nested `RenderOnce`
components may propagate framework failures with `?` and `Ok(...)` without changing the ordinary
`impl IntoElement` signature. `Result<T, AuthoringError>` is a hidden frame-local carrier in the
same lowering pipeline; an `Err` rejects only detached preparation, preserves the current Window
head, stops later child/batch consumption, and never invents a default Resource value.
Production-backed tests cover direct and nested reads, explicit retry after initial absence, and
partial-candidate placement reclamation. Failed candidates do not retain an automatic retry
interest; that remains U9 scheduling work. This closes the render-failure ergonomics debt, but does
not close U8's owned-work or R29 evidence work. Complete event families, retained products, and
consumer migration remain under their later owning units.

U8 exact handler-site checkpoint (2026-07-19): every pending direct listener and Window
Subscription callback now receives one opaque compact coordinate from the detached Window
candidate's shared counter. Runtime installation is canonicalized by site; Subscription binding and
UI advertisement sealing join by that coordinate and fail closed on duplicates or incomplete
association rather than inferring ownership from vector order or handler kind. Sealing strips the
preparation-only coordinate from retained bindings. Pending handlers validate their render attempt
separately. Regressions reverse same-kind input and deliberately diverge equal-key Subscription
declaration and installation order across placements. This closes a prerequisite for migrating
complete activation and input callback families, but does not itself delete the legacy retained
hook stores or complete ADR 0341.

U9 code-free retained-product checkpoints (2026-07-19): the retained text-input filter is now the
closed `TextInputFilterSpec` value, shared by declarative props and the kernel-owned editor state;
the arbitrary runtime and IMUI callbacks were deleted rather than adapted. Generic boundary
`Any`/`TypeId` output storage and the Canvas/ManagedSurface forwarding APIs are also gone. Canvas
accepts only the sealed indexed `BoundarySceneFragmentProduct`. Code-editor prepaint lowers its
transient `RowSceneReplayPlan` into that product, paint performs stable-ID lookup, and every
`SceneChunk` carries its exact resource closure. Replay fails closed when any referenced Canvas
resource has been released, evicts only that row, paints it directly, and schedules fresh prepaint.
Canvas prepaint creates sealed entries directly. VirtualList uses a concrete frame slot with
production key/reset/removal coverage; docking, minimap, and ManagedSurface now use direct or
specialized state.

Element child vectors are now ordinary frame-local values. The Window-owned
`Vec<Vec<AnyElement>>` pool and its diagnostic/analysis surface are deleted, so an ephemeral
authoring tree can no longer be retained merely to reuse allocation capacity. Historical perf
captures remain evidence for the allocation tradeoff; a replacement optimization must be an
epoch-bounded frame carrier with a safe-point proof.

The arbitrary element-state lag ring and its diagnostic/reporting surface are deleted. State that
is absent for one complete frame drops at the next boundary unless an explicit view-cache product
touches it; node/debug identity uses the separately named `node_gc_lag_frames` policy.

The first sealed Window pointer-gesture tracer is now live. `UiTree::pointer_gestures` owns active
code-free snapshots keyed by exact `(PointerId, MouseButton)` and participating `NodeId`. Down
records without a down hook; matching Up takes one owner, real Up clears the exact key, and real
Cancel clears only the matching pointer. Top-level cleanup also runs after capture-stop and before a
hook panic resumes, clearing stale capture only for the panicking terminal pointer. Compatible cache
hits preserve outstanding entries; retained kind transition,
actual element rebind, and node removal prune only the affected owner. The node-kernel extraction
guard restores the kernel before unwind resumes. The generic public `PointerRegionState` is deleted.
Material indication captures pointer origin in its recipe-local runtime with explicit PointerRegion
observers. Shadcn ContextMenu composition commits its exact Window anchor before invoking the
shared open policy. Production `Node` now retains the sealed `NodeKernel::Element` carrier with a
concrete boxed `ElementHostWidget`, rather than `Node::widget`; the trait-object test probe is
`#[cfg(test)]`. This is deliberately partial:
the retained `Widget` lifecycle, `ElementHostWidget` state, and legacy closure hooks remain measured
migration debts, not a final `ElementRecord` static-dispatch claim.

Layout-query region metadata and revisions now use a private sealed typed store instead of generic
element state. View-cache products record exact code-free region IDs, including nested cache
membership, and replay them without marker downcasts. Membership comes only from accepted elements
or the authoritative mounted frame, so a constructed-and-discarded region cannot leak into the
product. Inner cache hits join active ancestor builds, outer hits preserve independently reusable
nested products, and retained virtual-list reconciliation replaces membership from the
post-reconcile frame subtree. Missing records are filtered, removed row regions leave the cache
product, and absence for a complete frame prevents revision resurrection when an element key
returns. The mounted-subtree preservation walk remains a U9 scan debt.

Explicit action-route fallback membership is now a separate sealed frame store rather than a field
on arbitrary cache-boundary records. Parent-cache reuse touches accepted ordinary descendants while
cache keys remain cache-boundary-only; a four-frame regression proves three consecutive hits retain
the fallback root without rerunning its authoring closure.

Retained virtual-list rows now publish a separate product instead of borrowing the view-cache build
stack. View-cache and retained-row state products distinguish exact element identities from
owner-scoped slots, preserve authoring parent edges, and filter both through the final accepted
element closure. Cache-hit propagation retains that provenance across nested owners, so discarded
branches lose state and identity liveness while legitimate scope-only slots survive. Accepted raw
element roots remain valid even without an authored parent edge, while an empty replay authorizes
neither the boundary nor its state. Replay validates reusable elements first. Normal authoring
observations belong to the active nearest `ViewCache`; post-layout
observations belong to the mounted list host, never the synthetic row boundary or an
already-finalized cache fingerprint. Detached-period dependency freshness remains open.

`SelectableTextState` is the first generic element-state family converted end to end. A private
two-frame concrete store owns selection, caret, drag, and interactive-span data; cache and retained
products keep only set-backed sealed `KernelStateMembership` values. Cache reuse inherits membership
metadata, authoritative mounted topology filters it, and only then can state move to the next
generation. Missing topology clears membership, current-frame root resolution fences absent old-root
rebinds, and retained membership cannot create a partial product that suppresses complete replay.
Paint-cache replay joins the accepted owner, and inner cache hits join rebuilding ancestors. Missing
state drops after one complete frame without resurrection. Public raw access and the public state
type are gone, and a source gate prevents this family from returning through legacy generic access,
production type aliases, or ordinary/UFCS `TypeId` dispatch. The remaining generic state maps and
callback families stay explicit U9 debt.

`VirtualListState` is the second generic element-state family converted end to end. It is
crate-private, uses the same sealed two-frame membership protocol, and no longer stores the
callback-bearing third-party virtualizer. A concrete indexed-measurement kernel retains stable
keys, measured sizes, padding/gap, and a Fenwick prefix-sum index across render, layout, prepaint,
paint, cache hits, and retained reconciliation. It is the sole item-count owner, and entering
measured mode discards fixed/known size provenance before layout measurement. The public authoring surface remains declarative
`VirtualListOptions`/`VirtualListProps` plus `ScrollHandle`; production cannot recover the private
state through generic access or `TypeId`.

The obsolete declarative-only migration plan is also deleted. It still taught the frozen
aggregate kit, a direct legacy render entrypoint, and retained behavior objects as target
architecture even though ADRs 0338 and 0342 assign different final owners. Normative references now
point directly to the vNext ADRs, and both legacy ledgers retain zero-allowance tombstones for the
removed file.

The retention gate binds sixteen retained owners, analyzes 129 exact retained fields, scans 6,870
Rust files, and rejects resurrection of twenty-seven removed identifiers. Two exact field debts plus
two owner-coverage debts remain, so zero-debt mode intentionally rejects four findings. Two
migrated element-state families are additionally frozen against generic access and `TypeId`. The
retained `TextInput` owner is fully recursively classified, including exact standard-library
`RefCell` resolution that rejects local path impersonation. Rendered and candidate
global-observation products now retain only runtime-issued
`LegacyGlobalId`; runtime-owned compatibility state confines the legacy `TypeId` and typed value
until U21/U23 replace the bridge with exact Resources. `VirtualListPrepaintWindowOutput`,
`SceneChunk`, `TextInputProps`, `TextAreaProps`, and
`ResizablePanelGroupProps` are fully classified as concrete code-free products. Retained
single-line, multiline, and panel-fraction bindings carry only non-owning `ModelId` values. Their
text-control revision states synchronize same-node rebinds before ingress and treat an
`AlreadyLeased` read or write as recoverable temporary unavailability, while the panel binding
uses a sticky stale latch only for final release or a type mismatch because it always reads current
fractions for layout and interaction. Every binding fails closed after final owner release; the
panel binding additionally clears stale drag geometry and releases the matching pointer capture.
Terminal pointer events release an active panel drag before model access, so a transient model
lease cannot strand capture after pointer-up or cancellation. Core retained constructors and
migrated component structs accept or carry `ModelId`; application- or View-owned state owns the
strong model. ID-backed shadcn `Textarea` and `ResizablePanelGroup` constructors require `ModelId`
exactly, while conversion traits remain only for components that intentionally retain their own
strong models during U21/U22. Overlay requests, caches, active open-state records, toast specs, and
retained toast callbacks now follow the same non-owning rule. Cargo-provenance checks prevent
external value type impersonation. The raw identity constructor is migration-only because it
erases `T`; U21/U22 replace it with a typed Entity-derived public input and keep only an internal
code-free ID after lowering, so a wrong controlled-state type fails at compile time. Production
`Node::widget` is gone; incomplete Node coverage and the retained
`Widget` lifecycle remain explicit debt. The mechanism baseline protects 1,018 tests above its
unchanged 995-test minimum and now has contract digest
`37888ee6283a82d24eafe427ffebd8bfba390afa6cdaf015905802fd31907edf`. The last
`compat-retained-widgets` feature and `FixedSplit` helper are deleted; the retained split probe and
example now use the declarative `Flex` path.
A follow-up proves that a Window rebind, active-input topology transition, handler panic, and
interleaved pointer/button terminals cannot retain or misroute a prior gesture snapshot; a handler
panic also cannot leave capture behind for its terminal pointer.

This does not complete U9 or M2. The boundary scene product is local replay/diagnostic state, not a
complete Window frame manifest; ordinary UI therefore remains explicitly on FlatCompat until
U12/U18 establish a complete Window-level producer and close normal compatibility rendering.
Window Subscription delivery now uses a kernel-owned, deduplicated empty-to-ready index and the
current publication's exact source-to-prepared-rank map. Idle drains inspect zero source records;
sparse, concurrent, ordered, head-replacement, error-tail, cross-Window, and late-wake-panic
regressions lock the ready-subset path. Retained-owner coverage, cache/subtree/identity scan counters
and membership indexes, automatic retry interests, and the remaining interaction snapshots remain
incomplete.
Docking's complete paint input is now built
once per frame, but one paint-time `DockSpaceLayoutSnapshot` rebuild remains an explicit ADR 0342
associated frame-state gap.

U9 code-free identity and cache-boundary checkpoint (2026-07-27): the concrete element-state maps
now use sealed `ElementStateKey` values composed from element identity and a runtime-issued
`LegacyGlobalId`; retained keys no longer carry `TypeId` or type-name metadata. A current-frame
`ElementStateAccess` index adopts exact accesses from prebuilt declarative children when a cache
boundary records its concrete membership, preserving synthesized-overlay action hooks without the
deleted generic hook scan. Miss-fast unregistered-state queries still prepare the Window frame, so
two-frame aging cannot be delayed by a probe that never registers a kind. The three focused
regressions and the 100-case retention-policy suite pass; ordinary retention has four declared
debts and strict mode rejects exactly those four. U9 remains partial: final `WindowElementState` and
`Node` owner classification, retained Widget/ElementRecord dispatch, the complete Window-frame
product, and large-subtree performance evidence remain open.

U9 ScrollState sealed-state checkpoint (2026-07-27): `ScrollState` is the third generic
element-state family migrated into a crate-private `TwoFrameKernelStateStore`. One specialized
accessor now owns every production scroll-state access, and exact
`KernelStateMembership::Scroll` values participate in view-cache and retained-subtree replay. Its
intrinsic measurement cache and `ScrollHandle` graph are recursively sealed as code-free. Focused
tests prove deterministic eviction after one unaccessed generation, non-resurrection, and accepted
cache-hit replay. Exact production-reference fingerprints close direct-probe, inferred-factory, and
macro-wrapper source-gate bypasses; the 173-test scroll suite and all 1,311 `fret-ui` library tests
remain green. The
retention ledger now records 130 exact fields and three migrated state families while preserving the
same four explicit debts. U9 remains partial; this checkpoint does not close `ScrollbarState`, the
generic maps, retained callbacks, static node dispatch, or complete owner coverage.

U9 ScrollbarState sealed-state checkpoint (2026-07-27): `ScrollbarState` is the fourth generic
element-state family migrated into a crate-private `TwoFrameKernelStateStore`. Pointer event and
paint paths use one specialized accessor, and exact `KernelStateMembership::Scrollbar` values
participate in accepted view-cache, paint-cache, and retained-subtree replay. Hover and thumb-drag
values remain ordinary-frame interaction state rather than R34 structural-epoch snapshot data.
Focused tests prove deterministic eviction, non-resurrection, cache replay, and retained-membership
filtering; the source gate binds the complete production-reference inventory. All 177 scroll-named
tests and all 1,315 `fret-ui` library tests remain green. The retention ledger records 131 exact fields
and four migrated state families while preserving the same four explicit debts. U9 remains partial;
the generic maps, retained callbacks, static node dispatch, complete owner coverage, remaining
scan-free indexes, and interaction snapshot stay open.

U9 Pressable gesture-ownership checkpoint (2026-07-27): Pressable's default down-to-up transaction
now uses the Window-scoped pointer gesture ledger rather than a private value in generic element
state. The code-free snapshot contains exact down-time classification and owner-space position;
pointer, button, and mounted-node ownership remain exact through ordinary rendered frames and active
input-topology pruning. Red/green regressions prove that two intervening frames preserve pointer-up
classification and the two-pixel activation tolerance but reject three-pixel movement, and that a
direct PointerRegion/Pressable transition on one retained node cancels snapshot, capture, and pressed
state in both directions. The deleted `PressablePressTracking` identifier is a retention tombstone;
a semantic file boundary also rejects renamed generic transaction carriers and accessor aliases,
while allowing only `PressableActionHooks`. The removed-identifier count remains twenty-seven. All
1,317 `fret-ui` library tests remain green and the protected mechanism inventory grows to 1,018 tests
with digest `37888ee6283a82d24eafe427ffebd8bfba390afa6cdaf015905802fd31907edf`.
U9 remains partial with the same four declared retention debts.

U9 TouchPan gesture-ownership checkpoint (2026-07-27): Scroll and VirtualList no longer retain
`TouchPanScrollTracking` in the generic element-state maps. Their active touch-pan transactions use
the Window pointer-gesture ledger with explicit Scroll and VirtualList owner kinds, code-free start
and previous positions, threshold state, and capture ownership. A red/green regression proves that
Down survives two complete rendered frames before Move and still scrolls the parent while clearing
the Pressable state. A separate VirtualList journey proves the same two-frame survival, offset and
visible-range movement, capture continuity, and Cancel cleanup. Low-level regressions lock
threshold/delta behavior, capture reporting, terminal cleanup, same-kind preservation, and direct
Scroll/VirtualList transition cancellation. An alias-aware source boundary forbids every generic
element-state accessor in scroll dispatch; an exact production-wide accessor inventory prevents a
sibling-helper bypass; and the deleted carrier is the twenty-eighth removed-symbol tombstone. All
1,320 `fret-ui` library tests and 116 retention-policy tests pass; the protected mechanism inventory
grows additively to 1,021 tests with digest
`4c9a4651a8b10cb4cbed7e8c0cf5be1bdd86577fa8e19b51426525e2635a6c25`.
U9 remains partial with the same four declared retention debts.

### U9 Window retained-owner closure checkpoint (2026-07-27)

`WindowElementState` now has complete ledger coverage across all 76 fields. Seventy-four fields
recursively close over code-free values; `rendered_state` and `next_state` remain the two explicit
field debts. The checker rejects borrowed references in retained graphs, so retained identity
diagnostics copy source filenames into `Arc<str>`. Exact standard `Mutex` and `AtomicUsize` paths
are accepted only with recursive generic analysis. Review hardened the checker against standard
`Cow` borrowing and file-wide import-provenance leakage: imports now resolve per item and lexical
scope, including scoped `Drop` aliases, without polluting siblings. The real root-overwrite snapshot
also proves its filename remains owned after runtime release. Follow-up validation binds inner-glob
precedence, scoped glob-resolved `Drop` targets, block-local generic-state aliases, and unrelated
block-local shadow isolation to the same resolver. `Drop` trait aliases and cross-module re-exports
are resolved by identity rather than spelling, and an unresolved glob cannot hide a directly
spelled `Drop` implementation. All 136 retention-policy tests and all
1,329 diagnostics-enabled `fret-ui` library tests pass. Strict debt drops from four to three without
a new allowance: the two typed-`Any` fields plus incomplete `Node` owner coverage. U9 remains partial
until those debts, retained `Widget`/static `ElementRecord` dispatch, remaining scans and interaction
snapshots, and the complete Window product are closed.

### U9 Scroll auxiliary-state closure checkpoint (2026-07-28)

The third sealed family now owns its complete scroll-local mechanism graph in private
`scroll/state.rs`. The independent generic `ScrollMeasureCacheState`,
`ScrollLayoutProbeCacheState`, and `ScrollDeferredUnboundedProbeState` kinds are deleted; their
frame caches, last authoritative extent, and deferral DTO are concrete `ScrollState` fields renewed
by the same `KernelStateMembership::Scroll`. A red/green lifecycle regression proves that accepted
view-cache replay preserves the necessary cross-frame values, expires per-frame probe entries, and
never writes either typed-`Any` map. Direct regressions freeze exact cache-key identity, bounded
replacement, and next-frame extent seeding. All 181 scroll-named tests pass. The retention gate
reports 131 exact fields, two field debts, sixteen owners, one coverage debt, four migrated families, two
generic boundaries, and thirty-four removed identifiers across 6,871 Rust files. U9 remains
partial: the two generic maps, hook/user state carriers, Node/Widget closure, remaining scans and
interaction snapshots, and the complete Window product are still open.

### U9 Layer-interaction dispatch-receipt checkpoint (2026-07-28)

Outside-press default prevention no longer uses a retained element-state handshake.
`LayerInteractionLastRequest` is deleted rather than moved to another Window store, and the Escape
path no longer writes an unobserved result. Preview dispatch returns the start node's stack-local
`DefaultActionSet`; `DefaultAction::ClearFocusOnOutsidePress` carries the mechanism result back to
both mouse and delayed-touch callers without allocation, tick matching, or cross-frame ownership.
The original regression failed because the old path registered another generic state kind. The
final regressions prove that mouse and delayed-touch prevention keep focus without changing the
generic-state entry count, ancestors cannot suppress a sibling layer's caller-owned default, and
Escape adds no generic state after its permitted key hooks are prepared. The sixteen-test focused
selection passes. The generated oracle preserves every prior assertion, adds the delayed-touch and
exact-start tests, and grows the mechanism baseline from 1,021 to 1,023 tests above its unchanged
995-test minimum. Its digest advances to
`00c4f4d8a99df3cc298d60af30ff22e4dad276251073d2d6824185772af2daca`. The retention gate still
records 131 exact fields, two field debts, sixteen owners,
one coverage debt, four migrated families, and two generic boundaries across 6,871 Rust files; the
new deletion tombstone raises the removed-identifier count to thirty-five. Strict mode still
rejects exactly the same three debts. U9 remains partial until hook and arbitrary user state leave
the two generic maps and the Node/Widget, scan, interaction-snapshot, and complete Window-product
gaps close.

### U9 WindowFrame reverse-index checkpoint (2026-07-28)

`WindowFrame.instances` is now an encapsulated `ElementRecordStore` with authoritative by-node and
by-element indexes. Same-node replacement removes the old element binding, removal clears its
reverse entry, and duplicate element IDs fail closed. No caller can obtain `&mut ElementRecord` and
silently mutate the indexed identity; the only mutable escape is the exact `ElementInstance` field.
Normal frame identity lookup and retained virtual-list cache-hit seeding use the reverse index, and
the latter still requires `UiTree` live-attachment validation before reconciliation. A cache-hit
integration removes both normal identity seeds after topology synchronization and recovers the
exact attached host from the frame without repairing UiTree's index as a query side effect; a
paired unit test keeps the node and frame candidate alive after UiTree detachment and rejects it.
Five store tests include 10,000 distinct records with one visited candidate and same-identity
replacement. A token-aware retention-policy rule prevents any `instances.iter()` traversal from
returning in production lowering without treating comments, literals, or `cfg(test)` items as
violations. Policy validation and source scanning share one Rust lexer, including multi-character
punctuation. The complete 1,332-test `fret-ui` library suite, the 14-test index/retained-list
selection, and 140 retention-policy tests pass. The refreshed 1,030-test mechanism contract has
digest `146ad9bdf41b5700b42a739c2c5ccf7c63192fb6f6803c08b8c9f03eed5e63e2`; seven inline mount tests
join the protected domain, and every Rust oracle now binds its normalized test body as well as
individual assertions so dead-control-flow changes cannot preserve the contract. U9 remains
partial because the retained row callbacks,
mini-reconciliation algorithm, subtree/membership scans, typed-state maps, Node/Widget closure,
interaction snapshot, and complete Window product are still open.

### U9 production-behavior quarantine checkpoint (2026-07-29)

Production retained nodes no longer implement or store a behavior trait. `NodeKernel::Element`
contains the recursively sealed `ElementKernelState`, and shipping phase operations are inherent
methods on concrete kernel types. The separate `#[cfg(test)] TestNodeBehavior` interface preserves
focused mechanism probes without entering production compilation. All 26 `Node` fields now have
exact owner-ledger coverage, which removes the final owner-coverage debt without pretending that
the current universal dispatcher is ADR 0342's final topology.

The zero-consumer `ResizableSplit` implementation, its tests, and its runtime log setting are
deleted. `CommandScope::Widget` is renamed to `CommandScope::FocusedNode`, matching its actual
focus-rooted bubbling semantics across runtime, UI, diagnostics, examples, and ecosystem
consumers. `Widget`, `ElementHostWidget`, `ResizableSplit`, `resizable_split`, and
`resizable_split_log` are production tombstones, so the deleted generation cannot re-enter under
its former identifiers.

The retained-zone gate now reports 131 exact fields, two field debts, sixteen owners, zero coverage
debts, four migrated state families, two generic-state boundaries, forty removed identifiers, and
6,869 production Rust files. The complete 1,907-test `fret-runtime` plus `fret-ui` corpus passes.
The frozen legacy-surface allowance shrinks by another eight rows and 46 callsites, from 37,927 to
37,881, without replacing or expanding an allowance. The mechanism baseline still protects 1,030
tests above its unchanged 995-test minimum. ADR 0342 binds the exact 229-test full-body fingerprint
transition from production behavior names to the test-only probe interface; no test, assertion
fingerprint, fixture, or threshold is removed, and the resulting contract digest is
`2c73b6f39ce002bf78a0a00978e764dd1a65f330cc435aab6ded4c8d236f090d`.
Review also synchronized the nine live diagnostic-script expectations from `"widget"` to
`"focused_node"`; the registry and protocol fixtures continue to validate those external command
trace strings. The three external authoring/UI-boundary fixture locks remove only the now-deleted
direct `fret-ui -> virtualizer` edge, so their required offline `--locked` compiles remain
reproducible.
U9 remains partial: `WindowElementState::{rendered_state,next_state}`, the universal
`ElementKernelState` dispatcher, static exhaustive `ElementRecord` phase routing,
record/local/products decomposition, code-free release batches, remaining scans and interaction
snapshots, and the complete Window product remain open.

### U9 exhaustive NodeKernel phase-routing checkpoint (2026-07-29)

The production `dispatch_node_kernel!` macro is deleted. All 41 retained lifecycle entry methods on
`NodeKernel` now use explicit exhaustive matches over the sealed production variant and the
`cfg(test)` behavior-probe variant. No wildcard arm is present: adding another production kernel
variant therefore makes every unimplemented phase a compile error. The retention policy tombstones
the deleted macro and rejects `_ =>` in the kernel owner, so a future change cannot collapse that
review boundary into an implicit fallback.

The focused all-target build and Clippy pass, and the complete `fret-ui` library suite passes
1,330/1,330. Retention validation passes all 140 checker tests and reports 131 exact fields, two
field debts, sixteen owners, zero coverage debts, four migrated state families, two generic-state
boundaries, forty-one removed identifiers, and 6,869 production Rust files.

This is still a partial U9 checkpoint. Every production match currently delegates to the same
universal `ElementKernelState`; exhaustive `ElementRecord`-kind phase routing, the
record/local/products split, code-free release batches, remaining scans and interaction snapshots,
and the complete Window product remain open.

### U9 retained kernel ownership split checkpoint (2026-07-29)

`ElementKernelState` no longer owns twenty-two unrelated flat fields. It now owns exactly three
sealed blocks: `KernelElementIdentity` holds stable element identity, `KernelLocalState` holds concrete
text and resizable-panel interaction state, and `KernelPhaseProducts` holds caches, resource
handles, transforms, and derived hit-test/focus/semantics flags. The retention policy promotes the
outer state to an exact owner and locks those three fields, so a future flat field is review-visible.

The all-target build and Clippy pass, the complete `fret-ui` library suite passes 1,330/1,330, and
all 140 retention-policy tests pass. The full ledger still reports 131 exact retained fields and
the same two typed-state debts, while the explicit owner count rises from sixteen to seventeen with
zero owner-coverage debt.

This is a structural ownership checkpoint, not final phase dispatch. `KernelElementIdentity` is
deliberately not called `ElementRecord`: it contains only `GlobalElementId`, while the universal
inherent methods still recover and match `ElementInstance`. Static exhaustive record-kind routing,
code-free release batches, remaining scans and interaction snapshots, and the complete Window
product remain open.

### U9 retained element record spine checkpoint (2026-07-29)

The identity-only block is replaced by an exact code-free `ElementRecord` containing stable
`GlobalElementId` and exhaustive `KernelElementKind`. The callback-capable current-frame carrier is
renamed to `FrameElementRecord`, and one exhaustive lowering from authoring `ElementKind` now
constructs both the current-frame `ElementInstance` and its retained kind. Node creation installs
the record together with the indexed element projection; reuse updates both through one `UiTree`
operation. A same-identity kind transition preserves the binding generation, while an element
rebind advances it and invalidates the old stable handle.

Phase entry now compares the retained identity and kind with the current-frame record before
recovering an `ElementInstance`. A mismatch fails closed, and installing a retained element record
on a non-element node aborts the frame instead of allowing partially updated topology. Focused
tests cover the atomic create path, same-identity kind transition, identity rebind, non-element
rejection, and frame/retained mismatch.

The retention gate reports 131 exact fields, two field debts, eighteen owners, zero owner-coverage
debts, four migrated state families, two generic-state boundaries, forty-five removed identifiers,
and 6,870 production Rust files. The mechanism baseline adds two regressions, protects 1,032 tests
above its unchanged 995-test minimum, and advances to contract digest
`8ab1b0150e6dde7afc5a57e29107191c4e72adffa866aac88dcb5f91d3e88fb3` without deleting a test,
assertion fingerprint, fixture, or threshold. This remains a partial U9 checkpoint: the record still
lacks final style, semantics, handler, and portable-product payloads, and every production phase
still enters the universal `ElementKernelState` dispatcher before matching `ElementInstance`.
Static record-kind routing, code-free release batches, remaining scans and interaction snapshots,
and the complete Window product remain open.

### U9 static command and platform-text routing checkpoint (2026-07-29)

Command dispatch, command availability, and platform text input are the first production phase
families that no longer recover a universal `ElementInstance`. One exhaustive retained-kind
capability table derives sealed `KernelCommandRoute` and `KernelPlatformTextInputRoute` values from
the retained `KernelElementKind`. Command props are cloned only after retained and current-frame
identity and kind agree; platform text routes select only the exact retained TextInput or TextArea
local slot. The layout-produced `KernelPhaseProducts::is_text_input` duplicate is deleted, so a
same-identity `TextInput -> Spacer` transition revokes platform text capability immediately instead
of waiting for another layout. Command availability selects the exact local TextInput or TextArea
slot authorized by the retained route. UiTree query, both edit forms, and post-paint snapshot use a
validated `PlatformTextInputFrame`, preventing an obsolete TextInputRegion frame from reviving hooks
after the retained kind changes.

The two phase families live in `host_widget/command.rs` and
`host_widget/platform_text_input.rs`. Retention policy seals both route enums and rejects any
`universal_element_instance(...)` fallback in either module. An exact production reference
inventory also freezes that dispatcher and both raw frame-record accessors through explicit aliases
and local re-exports. The extracted modules are 439 and 367 lines; `host_widget.rs` remains visible
at 969 lines. Six focused regressions, 125 affected command/text/focus tests, the complete
1,336-test `fret-ui` library suite, all-target check and Clippy, and all 145 retention-policy tests
pass. The retention ledger remains at 131 exact fields, two exact debts, eighteen owners, zero
coverage debts, four migrated state families, two generic boundaries, three universal-dispatch
identifiers, and forty-five tombstoned identifiers across 6,872 production Rust files. The
mechanism baseline protects 1,034 tests above its unchanged 995-test minimum and advances from the
retained-record digest `8ab1b0150e6dde7afc5a57e29107191c4e72adffa866aac88dcb5f91d3e88fb3`
to `0037d1375a84483f68a4ff3cfd191d8965dcda1a206a1d4fb4b6db7b41398bd2` with two additive tests and
no removed oracle, fixture case, threshold, or minimum.

This is not U9 completion. Final record style, semantics, handler, and portable payloads; static
layout, event/observer, accessibility, semantics, scroll, prepaint, measure, and paint routing;
code-free release batches; remaining scans and interaction snapshots; the two typed-state debts;
and the complete Window product remain open.

### U9 immutable production-source index checkpoint (2026-07-29)

The retention checker now constructs one build-local, deeply immutable Rust source snapshot for
all production analysis passes. The snapshot validates and reads each selected source once, parses
and tokenizes it once, deduplicates overlapping roots, precomputes root views, and exposes exact
case-sensitive path membership. Drop discovery, removed-symbol checks, migrated-state resolution,
generic and universal reference inventories, boundary rules, forbidden-token rules, and lazy
module-surface resolution consume only that snapshot; no analysis pass can perform later source
I/O or parse a second copy.

The deterministic regression observed the old normal and strict paths reading, lexing, and parsing
one representative production source `(4, 3, 2)` times and now requires `(1, 1, 1)`. Snapshot tests
also bind deep immutability, stable ordering, overlapping-root deduplication, build-local freshness,
literal configured paths, exact-case lookup, post-build disk-mutation isolation, and fail-closed
replacement during an open read. The production checker keeps the exact 6,872-file inventories and
two declared debts unchanged while reducing the observed run from the 315.46-second pre-index
baseline to 249.95 seconds on the same local checkout.

This is not U9 completion. The stable migrated-state path and re-export resolver still need their
own deep modules, generic-access policy still needs exact accessor-definition identities, and the
remaining static phase families, two typed-state debts, release products, scans, and complete
Window product remain open.

### U9 definition-bound retention analyzer checkpoint (2026-07-29)

The 4,200-line retention checker is now an approximately 1,800-line composition and CLI boundary over one-way
deep modules for immutable contracts, Rust syntax, reference resolution, shared reference scans,
retained-type analysis, and migrated-state enforcement. No package module imports the CLI, the
resolver consumes only the immutable source index plus neutral declared Rust paths, and retained
policy, Cargo trust, and Drop classification stay outside the resolver. The CLI directly re-exports
moved implementation objects so existing tool consumers keep one type and function identity rather
than a copied compatibility implementation.

Generic element-state and universal dispatch inventories now bind nineteen and three exact
source/function definitions with one canonical local Rust path each. Definition identity includes
the Cargo package root, and method definitions bind the nominal `impl` owner rather than a re-export
or the file containing the `impl`. Direct references, function-namespace globs and re-exports,
explicit UFCS, use aliases, simple local function-item aliases, and fully classified methods share
one index. Unrelated same-named functions and same-shaped `crate::` paths in another package do not
enter the contract; missing, ambiguous, empty, or misbound definitions fail closed. Removed
identifier-list fields are rejected rather than silently ignored. Candidate-name closure remains
only a prefilter before exact resolution, not a correctness boundary.

All 180 checker regressions pass. The production normal gate passes across 6,872 Rust files in
71.04 seconds, down from this slice's unfiltered 440-second run and the source-index checkpoint's
249.95-second observation. Strict mode takes 66.14 seconds and rejects exactly the same two
`WindowElementState` typed-state debts. Timings are supporting evidence; exact inventories,
definition identity tests, and strict debt coordinates remain the contract.

This is not U9 completion. The two typed-state maps, remaining static phase families, code-free
release batches, subtree/membership indexes, interaction epoch snapshot, and complete Window
product remain open.

## M3 - Renderers, hosts, and live adapter

Units: U12-U13, U11, U18-U19.

Exit when backend-neutral target leases drive native and web hosts, wgpu stays in composition,
normal FlatCompat use is closed, native Subsecond is isolated behind the coordinator, and web uses
the deterministic full-reload contract.

## M4 - Public composition and migration

Units: U14-U15, U24, U16, U21-U22.

Exit when the taught facade, headless/primitives/recipe owners, public defaults, and diagnostics are
coherent; packaged cold-author and third-party Extension preflight pass; and every in-tree
component, domain crate, app, scaffold, example, and current document is migrated.

## M5 - Deletion and registry V1

Units: U20, U23, U17.

Exit when all old packages, APIs, feature forwarding, and allowances are deleted; one exact-version
vNext release wave is consumed from crates.io; and the external-workbench plan explicitly owns the
later real V1-to-V2 validation.
