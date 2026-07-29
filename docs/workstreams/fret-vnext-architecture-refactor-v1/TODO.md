# Fret vNext Architecture Refactor v1 - TODO

Status: Active

Last updated: 2026-07-29

Plan: `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`

Only this file records unit progress. A checked unit requires its test scenarios and applicable
Verification Contract gates to have observed results in `EVIDENCE_AND_GATES.md`.

- [x] **U1 - Freeze vNext contracts and active truth**
- [x] **U2 - Lock baselines, package roles, and migration gates**
- [x] **U3 - Establish concrete runtime and epoch ownership**
- [x] **U4 - Implement scoped Resources**
- [x] **U5 - Implement transactional Extensions**
- [x] **U6 - Make Task and Subscription quiescent**
- [x] **U7 - Remove UiHost propagation and merge UI integration**
- [ ] **U8 - Land the sole View/RenderOnce/IntoElement path**
- [ ] **U9 - Make retained products code-free and scan-free**
- [ ] **U25 - Produce trustworthy patch manifests**
- [ ] **U10 - Add the runtime patch coordinator**
- [ ] **U12 - Establish the backend-neutral render contract**
- [ ] **U13 - Establish the native host**
- [ ] **U11 - Isolate Subsecond and supervise native restart**
- [ ] **U18 - Close normal FlatCompat by render class**
- [ ] **U19 - Establish the web host and full-reload truth**
- [ ] **U14 - Establish headless, primitives, and recipe owners**
- [ ] **U15 - Recompose facade, defaults, diagnostics, and startup**
- [ ] **U24 - Run packaged cold-author and Extension preflight**
- [ ] **U16 - Migrate shared component and recipe consumers**
- [ ] **U21 - Migrate domain ecosystem waves**
- [ ] **U22 - Migrate apps, scaffolds, gallery, and current docs**
- [ ] **U20 - Delete the old host stack and aggregate dependents**
- [ ] **U23 - Delete the old API generation and remaining crates**
- [ ] **U17 - Publish coherent vNext V1 and hand off external validation**

## Completed slice

- U7 binds `fret-ui` directly to concrete `fret_runtime::Application` without a replaceable
  application-container trait, removes host parameters from `UiTree`, `ElementContext`, widgets,
  and retained/declarative consumers, and keeps `ActionCx` capability-scoped rather than exposing
  `Application` or raw `ModelStore` access.
- Accessibility action convergence now belongs to `fret-ui`; event, command, effect, timer, drag,
  observation, focus, layout, semantics, transform, paint-cache, and view-cache behavior remains
  covered by the unchanged workspace mechanism suites.
- Native-free, renderer-free, native-app, web-app, and mobile host-common profiles pass. The
  obsolete `fret-ui-app` package was deleted once its reverse-dependency ledger reached zero rather
  than preserving an empty bridge until U23.
- The active legacy-surface gate replays the fixed U7 transition base before requiring an immutable
  checkpoint, permits only bounded directional rewrites, and binds the resulting callsites in a
  separate checkpoint commit rather than growing the old-surface allowance. When a PR comparison
  base predates activation, the gate uses only the first committed checkpoint binding after proving
  its ledger and source tree retain the complete baseline; an unreadable, malformed, or pre-shrunk
  binding remains a failure.
- U8 has a partial checkpoint: the production View/RenderOnce/IntoElement language, allocation-free
  constrained output sinking, a supported advanced parent namespace, Resource-only ComponentCx,
  direct Entity child lowering, explicit Fragment roots, placement-local observations, one runtime
  Window head, detached UI publication, exact current-head invalidation, a composed parent/two-child
  cross-Window tear-out journey, owner-bound listener lowering, inactive handler installation,
  immutable membership, per-placement child lifetime owners, and shared panic-isolated
  single-/multi-Window retirement are live behind production-backed downstream gates. Placement
  owners persist across same-placement republication and close exactly on new candidate-owned
  placement abort/omission, head retirement, Window close, or ancestor Entity close. Overlapping
  parent/child close roots merge, and UI-managed Window shutdown waits for placement
  unregister/callback acknowledgement before Resource teardown.
- The runtime-internal U8 Window Subscription transaction is now live: declaration identity is
  exactly `(placement, stable key)`, reuse additionally requires an exactly equal complete
  code-free descriptor and swaps only the callback binding,
  changed/removed sources lose current-head reachability before physical unregister, all new
  sources reserve executor admission before activation, and the post-commit swap retains exclusive
  Application authority until activation and retirement finish. Partial reservation runs zero
  activators; source state and reverse indexes become cancellation-reachable before owner reaping;
  failure keeps the committed head while requesting sticky restart. Managed Subscription
  capabilities prevent generic ingress bypass; exact affected-Window retirement, source
  registry/census reaping, count/payload/aggregate-byte ingress budgets, and Application-shutdown
  receiver fencing are proven. Reversed declaration input still activates in stable
  placement/key order; a middle activation failure drops the entire unstarted tail and every
  unused permit; an unbound Window aborts all prepared sources before restart, while an empty
  activation completes without a platform binding. The UI result carries the already-committed
  publication ID when activation requires restart.
- Safe `ViewCx::subscribe` now lowers a typed Window source and update callback through that sole
  transaction without exposing activators, byte payloads, permits, source IDs, or Application
  authority. Exact Send/Local driver kind is descriptor state, mixed-lane reservation is atomic,
  and narrow `fret-host-winit` focus plus `fret-host-web` document-visibility adapters implement
  target registration and cancellation fencing. The web adapter retains exact hub identity until
  DOM cleanup and quarantines a still-registered callback if removal fails. Native registration is
  executed; the browser journey and production wasm Local executor are target-compiled, but the
  browser journey remains unexecuted pending a supported WebDriver.
- Direct listeners and Window Subscription callbacks now reserve an opaque compact handler site
  from a counter shared by every render attempt in the detached Window candidate. Runtime
  installation is canonicalized by site, while preparation and UI sealing associate callbacks by
  that exact coordinate and reject duplicate, missing, or extra sites; matching kind or vector
  position is never enough. Sealing strips the preparation-only coordinate from retained bindings.
  Reversing two same-kind handlers and deliberately diverging equal-key Subscription declaration
  and installation order across placements both preserve the intended callback. The coordinate
  stays `#[doc(hidden)]` cross-crate transaction metadata rather than adding a thirteenth taught
  noun or a cross-publication identity.
- Render-time Resource failures now use a transparent `Result<T, AuthoringError>` lowering carrier:
  ordinary View and nested RenderOnce code can use `?` plus `Ok(...)`, while a failed detached
  candidate leaves the current Window publication unchanged. Required absence remains an error;
  optional absence remains `Ok(None)`. Child and batch lowering stop after the first error, and an
  initially missing provider can recover through an explicit publication retry. Automatic
  failed-candidate retry interests remain U9 scheduling work.
- Review rejected exposing raw Task/Subscription setup tickets through `UpdateCx`: registration
  without atomic execution or bounded owner delivery is not an ordinary authoring API. The
  replacement Send and Local Task lanes bind one dispatcher/spawner pair only during Application
  construction, reserve execution plus a 4,096-slot completion permit before carrier publication,
  and deliver typed output through 1,024-entry fair fixed-point batches. Entity-owned Subscription
  now uses the shared sealed Source protocol, reserves driver plus per-source ingress before owner
  publication, and drains bounded code-free payloads through exact owner/origin/type validation.
  Raw tickets, ingress, permits, dispatcher handles, and Application registration/invocation remain
  unavailable to ordinary authors. Cancellation, owner close, decode failure, activation failure,
  stale identity, and Window placement retirement fence exact sources; owner-driven placement
  close also reaps an active source before a replacement publication without touching a sibling.
  The U8 interface freeze now makes `Task` non-generic, fixes one canonical Source decoder per
  `SourceCodec` kind/schema pair, provides the safe `fret::sources::byte_channel` Entity Source family, retains
  bounded live/recent Source failure diagnostics, and returns a budgeted `AsyncWorkPoll` for host
  scheduling. The current native/web `fret-launch` runners now consume one runtime budget per
  event-loop turn and schedule exactly one proxy wake for `Yielded`; native retains pending repoll
  intent and keeps the loop polling until a later turn consumes it, while Web retains the intent,
  queues a redraw, and schedules another event-loop turn rather than relying on a same-batch wake.
  The async lifecycle checker freezes the direct receiver-bound runner edges, their unconditional
  wake callbacks, both target fallbacks, and the sole runner poll reference owner. The pinned AST
  scorecard covers the U8
  stateless-child, stateful-child, and owned-work corpus. U8 remains open for broader safe
  source/event families and expansion from that U8 corpus to full author journeys.
- Released placement/Entity Resource dependencies now stay dead, and a composed cross-Window
  `ViewCx::subscribe` tear-out retires only the source binding while the target keeps its fixed
  Window Resource scope and callback. The final `fret-ui-primitives` owner now provides production
  `AspectRatio` and `VisuallyHidden` components through `RenderOnce`, with typed children and no
  legacy kit/context/conversion dependency. U8 remains open for complete native/web and first-hour
  scorecard journeys and complete input/source families, which belong to U9/U13/U19;
  complete code-free Window products belong to U9; final facade, consumer, example, and current-doc
  deletion belongs to U15/U16/U21/U22/U23. Those downstream migrations remain final U8 acceptance
  dependencies, but they are not additional U8 mechanism implementations. Structural epoch rebuild
  remains explicit U10 acceptance.
- U9 has partial checkpoints for both retained text policy and frame products. Text-input insertion
  policy is now a closed value retained in props and kernel state; the arbitrary runtime/IMUI
  callback surfaces and their behavior test are deleted. Generic boundary `Any`/`TypeId` output
  storage and the Canvas/ManagedSurface forwarding APIs are also deleted. Canvas now publishes only
  a sealed indexed `BoundarySceneFragmentProduct`; code-editor prepaint lowers its transient
  `RowSceneReplayPlan` into that product, paint resolves entries by stable fragment ID, and every
  `SceneChunk` owns its exact resource closure. Replay requires every referenced Canvas resource to
  remain present; otherwise the exact stale row is evicted, painted directly, and scheduled for a
  fresh prepaint. Canvas prepaint now creates a sealed entry directly instead of returning a
  storable scratch carrier. VirtualList uses a concrete frame slot with production key/reset/removal
  coverage, while docking, minimap, and ManagedSurface use direct or specialized state instead of a
  generic phase bus.
- Element child collection is frame-local again: the Window-owned `Vec<Vec<AnyElement>>` pool,
  its restore/take API, retained-memory diagnostics, frame counters, parser/report projections, and
  implementation-only growth tests are deleted. Historical captures remain historical evidence;
  current code cannot recreate the cross-frame carrier. Any future allocation optimization must
  use an epoch-bounded frame arena rather than Window state.
- Element state no longer survives temporary absence through a time-based lag ring. Normal access
  and explicit view-cache membership may move state from the immediately previous frame; otherwise
  it drops at the next frame boundary and cannot resurrect by key. Node/debug-identity reclamation
  remains a separate `node_gc_lag_frames` policy, and current diagnostics no longer publish lag
  metrics.
- Pointer transactions are the first retained family moved into a Window-scoped sealed ledger
  rather than node state. Active transactions are keyed by exact `(PointerId, MouseButton)` and
  participating `NodeId`. PointerRegion and Pressable entries contain only four code-free hit
  classifications plus owner-space down position; Scroll and VirtualList entries contain only
  code-free touch-pan coordinates and capture flags. PointerRegion records classification,
  Pressable uses the ledger for its default down-to-up activation transaction, and both scroll
  owners use it for touch-pan arbitration instead of generic element state. Down records without
  requiring a hook; matching Up takes one owner, real Up clears the exact key, and real Cancel
  clears every button for that pointer. Top-level cleanup also survives capture-stop and a hook panic;
  the panic path clears stale capture for that terminal pointer while normal PointerUp keeps
  component-owned capture lifetime.
  Rebinding to a different Window clears every entry. Repeated `ViewCache` hits preserve outstanding
  entries, but an owner must remain continuously reachable from the active input forest: node-kind
  change, actual element rebind, node removal, child detachment, root replacement, visible or
  hit-testable layer deactivation, and activation of a blocking overlay prune invalid ownership.
  Same-kind cache hits preserve the transaction; a direct PointerRegion/Pressable or
  Scroll/VirtualList transition and an element rebind cancel the old transaction and capture, and
  leaving Pressable clears its exact Window pressed target. Touch-pan threshold, delta, capture,
  terminal cleanup, and survival through two ordinary rendered frames are locked by focused
  Scroll and VirtualList regressions. A production-wide exact reference inventory prevents generic
  accessor use from moving into an unlisted helper, while semantic file boundaries retain their
  state-specific constraints. The node-kernel extraction guard restores the kernel before unwind resumes. The
  generic public `PointerRegionState` and private `PressablePressTracking` and
  `TouchPanScrollTracking` carriers are deleted. Material indication owns
  visual pointer-origin history in its recipe-local runtime through explicit observers. Shadcn
  ContextMenu evaluates immediate opening
  before it writes an anchor or arms touch long press; an accepted immediate open publishes its
  exact Window anchor before the shared open policy, while rejection rolls the anchor back and arms
  neither timer nor capture. Production `Node` now uses the sealed `NodeKernel::Element` carrier
  with a concrete boxed `ElementHostWidget`, rather than retaining `Node::widget: Box<dyn Widget>`;
  the trait-object test probe is
  `#[cfg(test)]`. The last first-party `compat-retained-widgets` feature and `FixedSplit` helper
  are deleted; its example now composes the split through declarative `Flex`. This is not final
  `ElementRecord` dispatch: the retained `Widget` lifecycle and complete Node field
  classification remain U9 debt.
- Layout-query region metadata and revisions no longer use a generic element-state marker. A
  private sealed typed store owns the records, while each view-cache build boundary records exact
  code-free region IDs derived from accepted elements or the authoritative mounted frame. A
  constructed region filtered out before mounting has no retained effect. Cache hits replay only
  those IDs, inner reuse joins every active ancestor build, outer reuse preserves independently
  reusable nested products, and retained virtual-list reconciliation replaces membership from the
  authoritative post-reconcile frame subtree. Stale records are filtered, removed rows leave cache
  membership, and a region missing for a complete frame cannot restore an old revision when its
  element key returns. The mounted-subtree preservation walk remains an explicit scan debt.
- Explicit action-route fallback roots no longer occupy a boolean field on arbitrary
  `ViewCacheBuildBoundaryFrame` entries. A private sealed frame store owns only fallback IDs;
  accepted ordinary descendants touch that membership during parent-cache reuse, while cache-key
  replay remains restricted to actual cache boundaries. A four-frame regression proves three
  consecutive hits retain the root and execute the authoring closure once.
- Retained virtual-list rows now use an independent rendered/candidate product. Both ViewCache and
  retained-row state membership distinguish exact element identities from owner-scoped slots;
  candidate identity-parent edges and state provenance commit only when reachable from the final
  accepted element tree, and cache-hit propagation preserves the distinction. Replay resolves
  reusable elements before touching state or identity.
  Accepted public raw roots seed the closure even without a parent edge, and a non-empty accepted
  set preserves legitimate boundary/synthetic state; a replay with no valid element preserves
  neither. Discarded branch state drops while accepted scope-only slot state remains live. Normal
  authoring observations stay on the active nearest `ViewCache`; post-layout observations stay on
  the mounted list host, never the synthetic row boundary or an already-finalized cache
  fingerprint. Detached-period dependency freshness remains an ADR 0343/U9 gap.
- `SelectableTextState` no longer enters the generic `Any`/`TypeId` state maps. A private sealed
  two-frame store preserves only the immediately previous generation, and set-backed code-free
  cache/retained membership is inherited before live mounted topology filters it and authorizes
  promotion. Missing topology clears membership. Current-frame root resolution prevents stale A-to-B
  rebind ownership, and membership cannot create a partial retained product that shadows complete
  replay; paint-cache replay and nested cache hits join the exact current products. Public raw access
  and the public state type are deleted. A configuration-driven source gate rejects legacy generic
  access, production type aliases, and ordinary/UFCS `TypeId` dispatch for this migrated family.
  Remaining generic state and callback families keep U9 open.
- `VirtualListState` is now the second sealed two-frame kernel family. All authoring, layout,
  prepaint, paint, cache, and retained-reconcile paths use one specialized accessor and exact
  `KernelStateMembership::VirtualList` values; the type is crate-private and cannot re-enter generic
  state or `TypeId` dispatch. Its retained measurement engine stores only keys, sizes, padding/gap,
  item count, and a Fenwick prefix-sum index without an outer count mirror. Entering measured mode
  clears fixed/known size provenance while measured keyed reorders retain layout results. `fret-ui`
  no longer retains the callback-bearing
  `virtualizer::Virtualizer` options or depends directly on that crate. The remaining generic maps,
  hook carriers, and retained-row callbacks still keep U9 open.
- `ScrollState` is now the third sealed two-frame kernel family. Layout, paint, semantics, pointer
  and wheel events, cache replay, and retained-subtree replay use one specialized accessor and
  exact `KernelStateMembership::Scroll` values. Its crate-private owner now lives in
  `scroll/state.rs`; the former generic `ScrollMeasureCacheState`, `ScrollLayoutProbeCacheState`,
  and `ScrollDeferredUnboundedProbeState` are concrete fields in that same sealed graph alongside
  intrinsic measurement keys and the code-free `ScrollHandle` state. Measure, layout, cache replay,
  and retained replay therefore renew one lifecycle rather than four independently keyed values.
  Focused regressions prove that a skipped frame grants exactly one generation of grace, a second
  skip drops the state without resurrection, accepted cache or retained membership preserves only
  authoritative state, per-frame probes still expire, and neither generic map is touched.
  Exact production-reference fingerprints also reject inferred factory and macro-wrapper bypasses.
  Direct regressions freeze exact cache-key identity, bounded replacement, and next-frame extent
  seeding. The removed-symbol manifest freezes all six deleted auxiliary state/key names. All 181
  scroll-named behavior tests remain green; the remaining generic families stay open.
- `ScrollbarState` is now the fourth sealed two-frame kernel family. Pointer-event and paint paths
  use one specialized accessor, while exact `KernelStateMembership::Scrollbar` values preserve
  only accepted cache and retained-subtree membership. Its crate-private hover and thumb-drag data
  remain ordinary-frame interaction state, intentionally stay outside the R34 structural-epoch
  snapshot, and reset on an epoch rebuild. Four focused regressions prove eviction,
  non-resurrection, view-cache and paint-cache replay, and retained-membership filtering without
  touching either generic map. Existing scrollbar drag behavior remains unchanged, and the exact
  production-reference gate rejects inferred factory and macro-wrapper bypasses.
- Pressable's default pointer transaction now uses the Window gesture ledger rather than the generic
  `Any` element-state maps. A down-time hit classification and position survive multiple ordinary
  rendered frames, remain exact by pointer, button, and node owner, and are consumed once by the
  matching Up. A focused regression preserves both pointer-up payload classification and the
  two-pixel activation tolerance and rejects three-pixel movement. A second regression proves both
  direct PointerRegion/Pressable transition directions cancel snapshot, capture, and pressed state
  on one retained node. The source-retention gate keeps the deleted private
  `PressablePressTracking` tombstone and permits generic element state in Pressable dispatch only
  for `PressableActionHooks`, including through resolved accessor aliases.
- Scroll and VirtualList touch-pan transactions now use the same Window gesture ledger rather than
  `TouchPanScrollTracking` in the generic `Any` maps. A touch Down survives two complete rendered
  frames before Move, then preserves the six-pixel threshold, previous-position delta, capture
  takeover, Pressable-state cancellation, and axis-mismatch bubbling behavior. Same-kind remounts
  retain the transaction; a direct Scroll/VirtualList transition, terminal Up/Cancel, owner removal,
  topology pruning, element rebind, or Window rebind clears it. The removed-symbol gate keeps the
  old carrier as a tombstone, and an alias-aware file boundary forbids every generic element-state
  accessor in scroll dispatch. A production-wide exact accessor-reference inventory rejects helper
  extraction outside that listed file unless the policy and its review evidence are deliberately
  refreshed.
- The retained-state identity slice is now code-free and scan-free at its concrete boundary: state
  maps use the sealed `ElementStateKey { element, kind }`, where `kind` is a runtime-issued
  `LegacyGlobalId`; no retained key stores `TypeId` or type-name metadata. A current-frame access
  index binds prebuilt declarative children to a cache boundary once exact `AnyElement` membership is
  known, preserving child action hooks across cache hits without the deleted generic hook scan.
  Miss-fast state queries still advance Window frame preparation before returning `None`, so unrelated
  state expires on the declared two-frame schedule. Focused regressions cover both failure modes.
- The obsolete declarative-only migration plan is deleted rather than amended: it taught
  the frozen aggregate kit, a direct legacy render entrypoint, and retained behavior objects as
  target architecture after ADRs 0338 and 0342 had rejected those owners. Its four prose links now
  point at the normative vNext contracts or are removed, and both legacy ledgers retain
  zero-allowance tombstones so the reduction remains auditable.
- Outside-press `prevent_default` no longer round-trips through the generic element-state maps.
  `LayerInteractionLastRequest` and its unused Escape write are deleted. Preview dispatch now
  returns a stack-local `DefaultActionSet`, records only the exact start node's prevented defaults,
  and lets the caller decide whether `ClearFocusOnOutsidePress` runs. This introduces no Window
  field, allocation, retained type, or tick-based side channel. A focused regression proves the
  prevented path keeps focus without adding a generic state entry; the unprevented, pointer-move,
  topmost-layer, delayed-touch, and canceled-touch paths remain green. The deleted carrier is a
  source-retention tombstone. Hook migration still keeps U9 open.
- `WindowFrame` element identity lookup is now bounded by a private `FrameElementRecordStore` reverse
  index rather than a full `instances` scan. Insert, same-node replacement, and removal update both
  directions through one boundary; duplicate element identities fail closed. Retained virtual-list
  cache-hit recovery can use only the unique frame candidate and then delegates live-attachment
  proof to `UiTree`. A cache-hit integration arms an object-scoped test fault that removes both the
  legacy `NodeEntry` and UiTree identity seed after topology synchronization and immediately before
  production reconciliation; it proves the frame candidate restores the same attached host without
  repairing UiTree's index as a query side effect. A paired unit probe keeps the node and frame
  record alive after detaching that host and proves the candidate is rejected. Five store tests
  include a 10,000-record/one-candidate bound, same-identity replacement, and the
  rebind/removal/duplicate failure paths; the retention source gate rejects any `instances.iter()`
  traversal in declarative lowering while ignoring comments, literals, and test-only bait. Policy
  validation and scanning share the same Rust lexer. This closes one U9 identity scan, not the
  retained row callback or transactional virtual-list membership work.
- The exact retention gate now binds eighteen retained owners, analyzes 131 unique exact retained
  fields, reports two exact field debts and zero owner-coverage debts, and prevents resurrection of
  forty-five removed production identifiers while scanning 6,872 Rust files. It also freezes
  four migrated element-state families against generic access, `TypeId`, and production-reference
  drift, enforces one Pressable file boundary that permits only the action-hook state family, and
  enforces one Scroll file boundary that permits no generic element state;
  its zero-debt mode rejects both remaining debts. Every retained `TextInput` field is
  recursively closed over
  sealed kernel DTOs, stable IDs/tokens, and exact standard containers; the checker accepts
  `RefCell` only through non-shadowed standard-library provenance. Rendered and candidate
  legacy-global observations now retain
  only process-unique runtime-issued `LegacyGlobalId`; `TypeId`, type metadata, and typed values stay in the
  runtime legacy owner arena. This hidden bridge is not a new authoring noun and is deleted when
  U21/U23 replace legacy globals with exact Resources. `TextInputProps`, `BoundTextInput`, `TextAreaProps`,
  `BoundTextArea`, `ResizablePanelGroupProps`, and `BoundResizablePanelGroup` now carry only
  non-owning `ModelId` values; the author-owned `Model` determines lifetime, and typed ID access
  fails closed after final release. Text controls retain explicit revision states and treat
  `AlreadyLeased` as recoverable temporary unavailability rather than final release; the panel
  uses a sticky stale latch only for final release or type mismatch because it always reads current
  fractions for layout and interaction. These states prevent same-node A-to-B leakage, reject
  keyboard, command, platform-text, and
  accessibility mutations after release, cancel text timers during a transient lease, and clear
  stale panel drag geometry before releasing the matching pointer capture. Terminal pointer events
  release active panel capture before model access, so `AlreadyLeased` cannot strand an ended drag.
  Core retained constructors and migrated component structs accept or carry `ModelId`; application,
  View, or `LocalState` keeps the strong owner. ID-backed shadcn `Textarea` and
  `ResizablePanelGroup` constructors require `ModelId` exactly; conversion traits remain only for
  components that intentionally retain a strong model during U21/U22. Overlay requests, cached declarations, active open-state
  records, toast specs, and retained toast callbacks likewise retain only IDs; stale identities
  close or no-op without extending owner lifetime. Cargo-provenance-bound external value trust
  rejects lexical `SmolStr` impersonation.
  The raw identity seam is explicitly migration-only: it erases `T`, as demonstrated by unconstrained
  panel-fraction literals compiling as `Vec<f64>` while the retained binding expects `Vec<f32>`.
  U21/U22 must replace every public raw-ID control with a typed Entity-derived input, retain the
  code-free ID only after lowering, and add compile fixtures that reject the wrong state type.
  The frozen v3 legacy-surface checkpoint now permits 37,881 callsites, down monotonically from the
  38,039 baseline. No allowance was expanded or replaced. U21 removes the remaining
  public Model doctrine and U22 migrates consumers to the final controlled-state contract.
  Every one of the 76 `WindowElementState` fields is now classified in the owner ledger: 74 recurse
  to code-free values, while `rendered_state` and `next_state` remain explicit exact debts. The
  checker rejects borrowed references in retained graphs, and identity diagnostics copy source
  filenames into `Arc<str>` at their retention boundaries. Exact standard `Mutex` and `AtomicUsize`
  paths are accepted only as recursively inspected closed-value containers. Standard `Cow` remains
  forbidden through exact path resolution, and import provenance is isolated per item and lexical
  scope so a function or sibling module cannot authorize unrelated retained state. The production
  `Node::widget` trait object and behavior trait are gone. All 26 `Node` fields and the recursively
  sealed `ElementKernelState` graph are classified, so owner coverage debt is zero. Focused test
  probes use `#[cfg(test)] TestNodeBehavior`. Every `NodeKernel` lifecycle entry now uses an
  explicit exhaustive match with no wildcard arm; `dispatch_node_kernel` is deleted and tombstoned,
  and the source gate rejects a future wildcard bypass in the sealed kernel owner.
  `ElementKernelState` is now an exact three-field retained owner: `ElementRecord`,
  `KernelLocalState`, and `KernelPhaseProducts` separate stable identity/kind, concrete local
  interaction state, and derived phase products. `ElementRecord` is an independent exact owner over
  `GlobalElementId` and exhaustive `KernelElementKind`; creation and reuse install it atomically,
  same-identity kind changes preserve binding generation, identity changes advance it, and phase
  entry rejects a mismatched `FrameElementRecord`. One exhaustive retained-kind capability table
  now projects sealed command/availability and platform text-input routes. Command routes project
  only exact typed frame props after identity/kind agreement; platform text routes select only the
  exact retained TextInput or TextArea local slot. UiTree Region query, edit, and snapshot entry
  points consume the same validated frame projection, so stale Region hooks cannot outlive a
  retained-kind change. Both static families are source-gated against the universal
  `ElementInstance` dispatcher, while a production-wide exact reference inventory binds that
  dispatcher and both raw frame-record accessors through explicit aliases and local re-exports.
  Platform text-input capability is no longer a layout-derived flag.
  Remaining production phase families still delegate to universal inherent methods, so final
  record payloads and the rest of static record-kind routing remain open. The mechanism
  baseline protects 1,034 tests above its unchanged 995-test minimum and has contract digest
  `0037d1375a84483f68a4ff3cfd191d8965dcda1a206a1d4fb4b6db7b41398bd2`. ADR 0342 binds the exact
  229-test full-body fingerprint transition caused by moving focused probes onto the test-only
  interface and the two additive cross-kind/stale-Region regressions; no prior test, assertion
  fingerprint, fixture, or threshold was removed. Its Rust oracles bind both assertion calls and
  each normalized test body, so moving an assertion into dead control flow is contract drift. ADR
  0342 also binds the
  panic-restoration access rename, the replacement of the retained split probe with the same
  no-widget-fallback assertion on declarative `Flex`, and the additive Pressable cross-frame and
  direct owner-kind cancellation regressions; the layout-query, action-route, cache-hit,
  terminal-cleanup, Window-rebind, active-topology, and node-lifecycle regressions remain protected.
- U9 remains open. `VirtualListPrepaintWindowOutput`, `SceneChunk`, `TextInputProps`, retained
  `TextInput`, `Node`, and the `ElementKernelState` data graph are now fully classified code-free
  products. Production `Widget`, `ElementHostWidget`, and zero-consumer `ResizableSplit` are deleted
  and tombstoned; command routing now names its actual `CommandScope::FocusedNode` semantics.
  The boundary-local scene product is not a complete Window frame manifest, so ordinary UI
  intentionally remains on FlatCompat; U12/U18 own a complete Window-level producer and
  render-class closure. Docking still rebuilds one
  `DockSpaceLayoutSnapshot` during paint; U9 cannot close until associated frame state removes that
  repeat without retaining another global/generic phase carrier. The Window Subscription drain now
  has a kernel-owned empty-to-ready source index, visits no source records while idle, and cannot
  strand a late wake-panic accounting failure. The retention checker now builds one immutable,
  build-local production-source snapshot shared by Drop, removed-symbol, migrated-state,
  generic-state, universal-dispatch, boundary, and forbidden-token passes. Normal and strict runs
  read, lex, and parse each selected source exactly once; no pass can fall back to filesystem I/O,
  overlapping roots are deduplicated, configured paths require literal directory-entry spellings,
  and module lookup uses exact snapshot paths instead of host filesystem case folding. The stable
  syntax, reference resolver, shared reference scan, retained-type analysis, and migrated-state
  passes now live in one-way deep modules that never import the CLI orchestrator. Generic and
  universal access policies bind exact source/function/package-root/Rust-path definitions instead
  of terminal identifier lists. Nominal `impl` owners, direct paths, lexical aliases, re-exports,
  function-namespace globs, explicit UFCS, local function-item bindings, and fully classified
  method names share one definition index, while unrelated same-named functions and identical
  `crate::` paths in another package remain outside the contract. Removed identifier-based policy
  fields fail closed. Before U9 closes, replace the current immutable simple-`let` function-item
  flow approximation with compiler-level facts or reject destructured, mutable-assignment, and
  other non-simple function-item escapes explicitly; do not extend the token model piecemeal. The 6,348-line
  `elements/runtime.rs` also remains a visible decomposition target: split
  stable retained-product, identity-diagnostics, and owner-ledger responsibilities only as the two
  typed-state maps leave, rather than moving those debts behind another module boundary. Cache,
  subtree, remaining membership/index, and complete Window-product zero-scan gates, automatic retry
  interests, and interaction epoch snapshots remain open. The exact `WindowFrame` element-identity
  scan is closed and protected against source re-entry. Strict mode currently rejects only the two
  `WindowElementState` typed-any fields. The structural identity/local/products grouping is landed
  and owner-inventory locked. Command/availability and platform text-input dispatch are the first
  two static retained-kind families; their raw universal access points now have an exact global
  reference inventory. Layout, event/observer, accessibility, semantics, scroll, prepaint, measure,
  and paint routing, code-free release batches, and the complete Window-frame product remain outside
  this checkpoint.
