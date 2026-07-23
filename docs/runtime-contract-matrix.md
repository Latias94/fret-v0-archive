# Runtime Contract Matrix (fret-ui)


## Upstream references (non-normative)

This document references optional local checkouts under `repo-ref/` for convenience.
Upstream sources:

- Floating UI: https://github.com/floating-ui/floating-ui
- gpui-component: https://github.com/longbridge/gpui-component
- Tailwind CSS: https://github.com/tailwindlabs/tailwindcss
- shadcn/ui: https://github.com/shadcn-ui/ui
- virtualizer (Rust): https://github.com/Latias94/virtualizer
- Zed: https://github.com/zed-industries/zed

See `docs/repo-ref.md` for the optional local snapshot policy and pinned SHAs.
This document is a *living checklist* for what the `crates/fret-ui` runtime provides, why it
exists, and which mature ecosystem reference we align with.

It is intentionally **mechanism-only**. In the vNext target, pure state belongs in
`fret-ui-headless`, neutral interaction/composition policy belongs in `fret-ui-primitives`, and
design-system policy belongs in recipe crates such as `fret-ui-shadcn`.

ADRs 0334-0344 define the accepted target. Their alignment advances independently from current
code evidence; most of the authoring, retention, and host target remains incomplete. Current code
paths in this matrix describe characterization or explicitly named U8/U9 migration evidence that
later units must preserve or deliberately close; they are not evidence that the complete vNext
public surface exists.

For a closure-oriented, module-by-module index (contracts → code → tests → demos), see:

- `docs/ui-closure-map.md`

## vNext Layering (GPUI mapping)

- `gpui` (runtime substrate) ≈ `crates/fret-ui`
- `gpui-component/crates/ui` (policy + recipes) is split across Fret's target headless,
  primitives, and recipe owners.

## 2026 vNext convergence addendum

The active convergence plan is
`docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`. The earlier phase plans remain
historical mechanism evidence; vNext absorbs their remaining scan, chunk-closure, and FlatCompat
work.
This addendum defines the runtime contract posture that the active plan implements.

Public identity and internal mechanism identity are separate:

- `Entity<T>` is the only public independently allocated mutable value identity and backs
  `Entity<V: View>`.
- `ResourceId` identifies a scoped ambient/shared slot and is not an Entity handle.
- `GlobalElementId`, `StableNodeHandle`, `NodeId`, `ViewId`, and `BoundaryId` remain internal
  element/tree/frame/boundary identities. None is a second user state model or may cross a code
  epoch as a typed Entity value.
- Every retained node, boundary product, scene/cache record, and queued descriptor must be
  code-free. Patch-domain callbacks, vtables, futures, typed values, and drop glue live only in
  owner/epoch registries or frame-local carriers cleared before a safe point.

`crates/fret-ui` should stay broad internally but narrow publicly:

- **Stable mechanism:** IDs, element hosting, layout vocabulary, routing, focus/capture, layer
  roots, outside-interaction observation, geometry queries, dirty propagation, `ViewBoundary`
  ownership, prepaint products, and scene-fragment emission.
- **Compatibility:** retained-widget authoring exports, explicitly classified advanced/raw app
  seams, debug/parity renderer oracles, and diagnostics alias readers while their replacements are
  being proven. Compatibility must be typed as compatibility; it must not masquerade as normal
  runtime behavior.
- **Out of scope:** Dialog/Popover/Menu/Tooltip policy names, Radix/shadcn recipe vocabulary,
  focus trap/restore policy, dismissal reason mapping, hover-intent policy, and recipe chrome
  defaults.

Current U8/U9 partial evidence fixes the authoring/publication and first retained-product direction
without claiming U9 closure:

- `fret-ui` depends on the concrete portable `fret_runtime::Application`; `UiTree`,
  `ElementContext`, and the concrete action context family no longer propagate an application-host
  generic inside the core UI crate.
- `fret-runtime` owns the current generational Entity, scoped Resource, typed handler, and
  Task/Subscription lifecycle mechanisms. U8 View attempts commit Entity/Resource dependencies per
  mounted placement and Window publication; legacy consumers still use the older Entity lane.
- `UiTree::publish_window_runtime_snapshots` refreshes input-context, key-context,
  shortcut-overlay, and command-availability services after current-tree mutation. This is a local
  snapshot boundary, not ADR 0344 atomic Window publication.
- U8 adds placement identity, a runtime-owned Window head, detached minimal candidates,
  publication-scoped dependency membership, and deferred retirement. Handler membership,
  production host wiring, `ViewCx::listener`, retained callback removal, and sealing every
  tree/accessibility/cache/virtual/query/interaction product remain future work. ADR 0344 is
  partially aligned, and concrete contexts in the unpublished transition are not a second
  supported authoring model.
- U9 deletes generic boundary `Any`/`TypeId` products and generic Canvas/`ManagedSurface` output
  transport. `BoundarySceneFragmentProduct` is a sealed indexed product; Canvas prepaint directly
  produces sealed entries instead of exposing a storable scratch carrier; VirtualList keeps a
  dedicated concrete slot; and Code Editor lowers its typed row plan before publication and
  resolves fragments by stable ID during paint. Every replay first proves that its exact
  `SceneChunk` resource closure is still resident and otherwise fails closed, evicts the stale row,
  and schedules a new prepaint. Docking keeps only cross-frame panel sizes in Window-owned domain
  state; its full paint state is now built once per frame, but paint still rebuilds one layout
  snapshot until ADR 0342 associated frame state lands. Minimap reads laid-out child bounds without
  a retained phase product. Failed product construction clears the retained slot explicitly,
  preventing same-key reuse of stale boundary data.
- Element child vectors are frame-local; the Window-owned `AnyElement` vector pool and its current
  diagnostics/analysis contract are deleted. Any replacement must be an epoch-bounded frame arena.
- The retained-zone gate records 76 exact retained fields, 8 temporary field debts, 16 retained
  owners, 4 owner-coverage debts, and 26 removed production identifiers across 6,865 Rust files.
  `TextInputProps` and its retained binding carry a non-owning `ModelId`; author-owned model lifetime
  is enforced by borrowing core and recipe constructors. Same-node rebind resets the prior editor
  state before ingress, and stale ID access rejects keyboard, command, platform-text, and
  accessibility mutation. External value trust is Cargo-provenance-bound rather than lexical.
  Text area and resizable panel props remain exact strong-model debts. Zero-debt mode rejects all
  12 remaining debts, so ADRs 0327, 0336, and 0342 remain partially aligned.

The convergence target is GPUI-aligned but Fret-owned:

- `GlobalElementId` is declarative path identity for state, diagnostics, and authoring selectors.
  It is not a liveness oracle.
- `StableNodeHandle` is the window-local live binding handle and must include enough slot plus
  binding or attachment generation information to reject stale detached nodes and deleted-slot
  reuse. It is not a `NodeId` wrapper.
- `NodeId` is the current retained tree placement used by mechanisms that operate on the current
  tree. It does not substitute for declarative element identity, stable node liveness, or view
  identity.
- `ViewId` is the current 0.1 maintainer vocabulary for dirty execution boundaries. It is an independent
  window-scoped token allocated by `ViewBoundaryStore` from stable boundary keys, preferring
  `GlobalElementId` for declarative roots. The old `ViewId(pub NodeId)` wrapper and live-`NodeId`
  derived `ViewId` helper are deleted.
- `BoundaryId` is cache/execution boundary identity. The old `BoundaryId(NodeId)` wrapper and
  `SecondaryMap<NodeId, ViewBoundaryState>` storage are deleted; the boundary store now owns
  independent boundary records plus explicit live-node projection indexes.
- `ViewBoundary` owns phase products only when the product is boundary-local: layout results,
  prepaint state, boundary hitbox inputs, reusable boundary semantics subtrees, boundary text-layout
  indexes, boundary scene fragments, and boundary paint-cache entry metadata.
- View-cache-owned layout/paint observations are attributed at record time through
  `ObservationSubscriber::Boundary(BoundaryId)` while preserving per-node cleanup. The old
  post-layout/post-paint cache-root observation collapse bridge and its current frame-stat exports
  are deleted.
- Window/layer-forest products stay window-owned: dispatch snapshots, command routing and
  availability, final semantics snapshots, hit-test path routing, focus/capture state, active layer
  roots, modal barriers, and tree-wide paint recording.
- Current-frame liveness must be answered from frame/boundary topology, dispatch snapshots, and
  boundary records rather than retained-parent repair. `Node.parent` is a retained storage
  invariant and debug/assert signal, not the normal authority for focus, scroll, semantics, command,
  layer attachment, cache-root lookup, or dirty propagation.
- Retained-node repair must be measured through stable-handle diagnostics and a non-mutating
  would-repair shadow oracle before normal parent repair is deleted. A zero-repair metric is not
  enough after repair has been disabled.
- Renderer-facing work should prefer retained scene chunks with closure metadata,
  resource-generation keys, render-plan reuse, and dirty upload ranges over whole-scene
  encode/upload when a local edit is observable. Supported chunk payloads must encode from chunk
  ops directly. A complete flat scene may remain an explicit compatibility input during migration,
  but it is neither a hidden chunk payload bridge nor chunk-native evidence.
- Normal renderer input must not mix flat-scene semantics with diagnostic or boundary-local chunks.
  `BoundarySceneFragmentProduct` proves only local replay closure; it cannot prove complete ordered
  Window-frame coverage. The old `UiTree`/`UiFrameCx` manifest projection and bootstrap UI manifest
  hook are deleted, so ordinary UI currently submits its complete flat scene through explicit
  `FlatCompat`. This preserves pixel semantics but is not chunk-native performance evidence.
- The renderer's explicit source-selection contract remains available to a producer that can prove
  a complete manifest. Evidence anchors are `RenderSceneSourceSelection` in
  `crates/fret-render-wgpu/src/renderer/mod.rs` and `FrameAssembler` in
  `crates/fret-render-wgpu/src/renderer/render_scene/frame_assembler.rs`. Native/web launch may use
  `RenderSceneSourcePolicy::chunk_manifest_when_supported()` only after such a complete product is
  supplied. `SceneChunkManifestEntry` order identity and structured unsupported reasons remain part
  of that target; a boundary-local manifest never satisfies the full-frame precondition.
- U12/U18 own the complete Window-level producer and ordinary-UI `FlatCompat` retirement. Until
  then, diagnostics must distinguish explicit compatibility frames from authoritative chunk frames
  and must not infer coverage from a non-empty boundary product.
- Text chunk closure must be shaping-aware before full-blob text helpers are retired: WGPU
  `TextShape` residency metadata should preserve cluster/run facts derived from `fret-render-text`
  so ligatures, RTL, combining marks, fallback font runs, selection/caret, decorations, and atlas
  reset generation remain coherent.
- Dirty geometry uploads are enabled stream-by-stream, not by buffer type alone. The supported
  partial-upload streams are resource-free quad instances and `viewport_vertices` for
  `VertexColor`-only chunks whose payload-plan shape, stream fingerprint, and full-stream coverage
  gates pass. `Image`, `ViewportSurface`, text, path, mask, material, clip, and effect-dependent
  streams remain full upload until their resource and side-table closure gates, fallback reasons,
  and per-stream write-count/byte budgets are explicit.

Current 0.1 bridge policy carried into vNext:

- The deleted `ViewId(pub NodeId)` and `BoundaryId(NodeId)` wrappers must not return. Parent repair
  in normal paths, GC reachability as liveness proof, full-blob text helpers in normal
  chunk/resource paths, stream classes without closure policy, and public-looking raw app seams are
  deletion targets. Flat `Scene` remains the explicit ordinary-UI source only until U12/U18 provide
  and prove a complete Window product; it becomes a deletion target at that gate, not before it.
- Debug/parity and compatibility are allowed only when they are named as such: `FlatCompat` is the
  current ordinary-UI compatibility source and also supports renderer parity oracles; full-blob text
  helpers are test/debug scaffolding; historical observation-collapse perf keys are compatibility
  inputs; and raw app/model seams are explicit advanced/raw imports. None may count as evidence for
  its intended replacement. `renderer_render_scene_source_*` counters must distinguish authoritative
  chunk frames, explicit compatibility frames, and structured unsupported fallbacks.
- Partial upload eligibility is stream-policy governed, not inferred from incidental range
  signatures. `QuadInstances` remain resident-partial capable with unbounded write-budget metadata;
  the only supported non-quad slice is resource-free `VertexColor` viewport vertices with a finite
  one-write / six-vertex budget. All paint, text, glyph, text-vertex, and path streams, plus
  viewport-vertex segments that carry image, viewport, mask, text, or path flags, must continue to
  report explicit full-upload fallback reasons rather than silently accepting dirty-range writes.
  U11 diagnostics expose the finite budget and distinguish unsupported stream policy from
  partial-write budget overflow.
- The deleted cache-root observation collapse bridge must not return. If observation fanout widens,
  it should widen from boundary/view subscribers rather than from descendant `NodeId` scans.
- Every retained bridge needs an owner, reason, measurable deletion gate, and follow-up path. An
  unowned compatibility path is out of contract for this pre-launch refactor window.
- Source-policy exceptions are not runtime mechanisms. They are public-surface quarantine records
  that must shrink as app-facing wrappers and generated starters land.

Source-policy gates are part of this contract. Passing dependency layering is necessary but not
sufficient: default tutorials, scaffold templates, and first-contact app examples must not import
raw `fret_ui`, raw `fret_core`, `UiTree`, `FnDriver`, retained widget contexts, or advanced preludes
unless they are explicitly classified as advanced/compat surfaces.

The root `fret-ui` public surface is intentionally narrower than the runtime's internal mechanism
modules. Resizable split chrome now stays on the explicit
`fret_ui::resizable_panel_group::ResizablePanelGroupStyle` mechanism path; the root no longer
re-exports it, and component-layer defaults remain in `ecosystem/fret-ui-kit` recipes.

## Contracts (P0)

### Event routing, focus, capture, and semantics

- **Module(s):** `crates/fret-ui/src/tree/mod.rs`, `crates/fret-ui/src/widget.rs`, `crates/fret-ui/src/focus_visible.rs`
- **ADR(s):** `docs/adr/0068-focus-traversal-and-focus-scopes.md`
- **Related ADR(s):** `docs/adr/0218-input-dispatch-phases-prevent-default-and-action-availability-v2.md`
- **Reference(s):**
  - WAI-ARIA Authoring Practices (APG): focus/keyboard interaction outcomes (policy lives in components)
- **Pointer capture arbitration (mechanism):**
  - When pointer capture switches to a different node mid-sequence (gesture arbitration), the
    previous capture target receives `PointerCancel` so it can clear pressed/drag state.
  - Evidence anchors:
    - Mechanism: `crates/fret-ui/src/tree/dispatch.rs`
    - Regression test: `crates/fret-ui/src/tree/tests/pointer_move_layers.rs`
- **Capture-phase pointer move opt-in (mechanism):**
  - `PointerRegionProps.capture_phase_pointer_moves` routes `PointerEvent::Move` via the Capture phase
    (root → target) so parent wrappers can observe moves even when a descendant has captured and/or
    stopped bubbling (gesture arena style arbitration).
  - Evidence anchors:
    - Contract surface: `crates/fret-ui/src/element.rs` (`PointerRegionProps`)
    - PointerRegion dispatch: `crates/fret-ui/src/declarative/host_widget/event/pointer_region.rs`
- **Runner snapshot seam (data-only):**
  - `fret-runtime::WindowInputContextService` publishes a window-scoped `InputContext` snapshot for
    runner/platform integration surfaces (OS menubars, etc.).
  - `edit.can_*` / `router.can_*` booleans embedded in that snapshot are best-effort until
    consumers overlay `WindowCommandAvailabilityService`; command-availability truth remains
    authoritative there.
  - `InputContext.window_arbitration` (`WindowInputArbitrationSnapshot`) is the single source of
    truth for window-level modal/capture/occlusion state. It is published by the UI runtime as part
    of the `InputContext` snapshot (no separate arbitration service).
  - Evidence anchors:
    - Snapshot service: `crates/fret-runtime/src/window_input_context.rs`
    - Snapshot type: `crates/fret-runtime/src/input.rs`
    - Publishing sites: `crates/fret-ui/src/tree/{dispatch.rs,commands.rs,paint.rs}`

### Overlay/layer substrate + modal barrier

- **Module(s):** `crates/fret-ui/src/tree/mod.rs`
- **ADR(s):**
  - `docs/adr/0067-overlay-policy-architecture-dismissal-focus-portal.md`
  - `docs/adr/0069-outside-press-and-dismissable-non-modal-overlays.md`
- **Reference(s):**
  - Radix UI primitives outcomes (policy level)
  - Browser inert/modality model: modal barrier makes underlay non-interactive

### Overlay placement solver (anchoring, flip, clamp, size)

- **Module(s):** `crates/fret-ui/src/overlay_placement/mod.rs`
- **ADR(s):** `docs/adr/0064-overlay-placement-contract.md`
- **Reference(s):**
  - Floating UI: `repo-ref/floating-ui` (contract vocabulary; not a DOM implementation target)
- **Related contract(s):**
  - Cross-frame anchor geometry for declarative elements: `crates/fret-ui/src/elements/mod.rs` (`bounds_for_element`, `root_bounds_for_element`)
  - RenderTransform-aware anchoring: `docs/adr/0082-render-transform-hit-testing.md` + `crates/fret-ui/src/elements/mod.rs` (`visual_bounds_for_element`, `last_visual_bounds_for_element`)
  - Stable overlay owner identity for declarative triggers: `crates/fret-ui/src/elements/mod.rs` (`GlobalElementId`), consumed via `ecosystem/fret-ui-kit` (`OverlayOwnerId`)

### Declarative layout vocabulary (Tailwind/CSS semantics)

- **Module(s):** `crates/fret-ui/src/element.rs`, `crates/fret-ui/src/declarative.rs`
- **ADR(s):**
  - `docs/adr/0057-declarative-layout-style-and-flex-semantics.md`
  - `docs/adr/0062-tailwind-layout-primitives-margin-position-grid-aspect-ratio.md`
- **Reference(s):**
  - Tailwind CSS: `repo-ref/tailwindcss` (semantic target)
  - Taffy: layout engine backend (implementation detail)

### Inherited foreground / `currentColor`-style paint cascade

- **Module(s):**
  - `crates/fret-ui/src/element.rs`
  - `crates/fret-ui/src/declarative/frame.rs`
  - `crates/fret-ui/src/declarative/mount.rs`
  - `crates/fret-ui/src/declarative/paint_helpers.rs`
  - `crates/fret-ui/src/declarative/host_widget/paint.rs`
- **ADR(s):** `docs/adr/0066-fret-ui-runtime-contract-surface.md`
- **Reference(s):**
  - GPUI/Zed style-context traversal outcomes for inherited text/foreground styling
  - shadcn/ui `currentColor` expectations for icon/text composition
- **Contract notes:**
  - `AnyElement::inherit_foreground(...)` stamps inherited foreground on an existing subtree root
    without adding a layout node.
  - Mount/paint traversal carries that foreground as scoped paint state rather than by inserting a
    wrapper-shaped element.
  - Explicit element colors remain authoritative; inherited foreground is a fallback for opt-in
    consumers such as text/icons/spinners.
  - Ecosystem authoring helpers may still expose transitional lowering APIs, but those helpers must
    preserve the original root's layout ownership (`fill`, `shrink`, sibling flow, and width
    constraints).
  - Evidence anchors:
    - Runtime carrier + traversal: `crates/fret-ui/src/element.rs`, `crates/fret-ui/src/declarative/{frame.rs,mount.rs,paint_helpers.rs}`
    - Paint application: `crates/fret-ui/src/declarative/host_widget/paint.rs`
    - Transitional ecosystem helper: `ecosystem/fret-ui-kit/src/declarative/current_color.rs`
    - Regression gates: `ecosystem/fret-ui-shadcn/src/{dropdown_menu.rs,select.rs,tabs.rs,input_group.rs,alert.rs,context_menu.rs,menubar.rs}` and `ecosystem/fret-ui-ai/src/elements/{message.rs,task.rs}`

### Scheduling (redraw, RAF, continuous frames lease)

- **Module(s):**
  - `crates/fret-runtime/src/effect.rs`
  - `crates/fret-launch/src/runner/mod.rs`
  - `crates/fret-ui/src/elements/mod.rs`
- **ADR(s):** `docs/adr/0034-timers-animation-and-redraw-scheduling.md`
- **Portability (execution/wake/timers):** Native: `exec.background_work=threads`, `exec.wake=reliable`, `exec.timers=reliable`; wasm: `exec.background_work=cooperative`, `exec.wake=best_effort`, `exec.timers=best_effort`; mobile (future): `exec.background_work=threads`, `exec.wake=reliable`, `exec.timers=reliable` (see `docs/adr/0184-execution-and-concurrency-surface-v1.md` and `docs/adr/0054-platform-capabilities-and-portability-matrix.md`).
- **Reference(s):**
  - GPUI/Zed `Window::refresh()` mental model: `repo-ref/zed/crates/gpui/src/window.rs`

### Scroll + virtualization contracts

- **Module(s):**
  - `crates/fret-ui/src/scroll.rs`
  - `crates/fret-ui/src/virtual_list.rs`
  - `crates/fret-ui/src/declarative.rs` (VirtualList element implementation)
- **ADR(s):**
  - `docs/adr/0047-virtual-list-data-source-and-stable-item-keys.md`
  - `docs/adr/0070-virtualization-contract.md`
- **Reference(s):**
  - virtualizer (Rust): `repo-ref/virtualizer` (primary)
  - gpui-component virtual list patterns: `repo-ref/gpui-component/crates/ui/src/virtual_list.rs`

### Rendering substrate (scene ops, clipping, shadows)

- **Module(s):**
  - `crates/fret-ui/src/paint.rs`
  - `crates/fret-ui/src/tree/mod.rs` (paint cache + deterministic replay)
- **ADR(s):**
  - `docs/adr/0055-frame-recording-and-subtree-replay-caching.md`
  - `docs/adr/0060-shadows-and-elevation.md`
  - `docs/adr/0063-rounded-clipping-and-soft-clip-masks.md`

### Theme/tokens baseline (shadcn semantic keys)

- **Module(s):** `crates/fret-ui/src/theme.rs`
- **ADR(s):** `docs/adr/0050-theme-config-schema-and-baseline-tokens.md`
- **Reference(s):**
  - shadcn/ui token semantics: `repo-ref/ui` (v4 taxonomy surface)

### Text input engine (IME/caret/selection; hard semantics)

- **Module(s):**
  - `crates/fret-ui/src/text_input/mod.rs`
  - `crates/fret-ui/src/text_area/mod.rs`
- **ADR(s):**
  - `docs/adr/0044-text-editing-state-and-commands.md`
  - `docs/adr/0046-multiline-text-layout-and-geometry-queries.md`
  - `docs/adr/0071-text-input-multiline-composition-contract.md`

## Notes

- `UiTree` + `Widget` exist as an internal hosting mechanism for declarative elements; they are not
  a public component authoring model (see ADR 0066).
