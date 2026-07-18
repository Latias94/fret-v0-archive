# Fret Architecture (Draft)

Fret is a GPU-first Rust application UI framework for desktop-first apps and editor-grade UI. It targets workflows such as docking, tear-off windows, embedded viewports, and layered rendering without owning editor or engine product domains. The platform strategy is **Windows/macOS/Linux first**, with a **wasm/WebGPU path**, and eventually mobile.

This document intentionally focuses on decisions that minimize future rewrites.

If you are new to the repository, start with `docs/README.md`.

## vNext Architecture Authority and Current State

ADRs 0334-0344 define the accepted vNext target for public authoring, Entity/View identity,
scoped Resources, transactional Extensions, runtime code ownership, live-code transactions, crate
topology, rendering, target hosts, accessibility ingress, and capability-scoped UI handlers. Their
current implementation alignment is tracked individually in `docs/adr/IMPLEMENTATION_ALIGNMENT.md`.

The paths, crate names, commands, and code anchors described as current below are the runnable 0.1
implementation and migration evidence. They are not the canonical vNext API or final crate
topology. Characterized layout, focus, input, text, paint, semantics, docking, renderer, and
diagnostics mechanisms remain authoritative unless an explicitly named vNext ADR changes their
observable contract.

## Scope

Fret is a **UI framework** for editor-grade application surfaces, not an editor product or engine.

- Framework scope (in Fret): windowing/event loop boundary, UI runtime, docking UX infrastructure,
  command/keymap system, display list + renderer, viewport embedding contracts.
- Editor Product Domain (out of Fret): asset pipeline, scene/ECS model, selection/gizmo/tool systems,
  undo/redo history policy, project/build/indexing.

See `docs/adr/0027-framework-scope-and-responsibilities.md` and
`docs/adr/0328-product-language-and-ecosystem-positioning.md`.

## Architecture Decision Records (ADRs)

Framework cross-crate contracts are tracked as ADRs.

The active vNext hard-contract owners are:

- `docs/adr/0334-public-authoring-and-element-lowering-v2.md`
- `docs/adr/0335-scoped-resources-and-transactional-extensions.md`
- `docs/adr/0336-owned-runtime-code-and-code-free-retention.md`
- `docs/adr/0337-transactional-live-code-patching.md`
- `docs/adr/0338-vnext-crate-topology-and-host-boundaries.md`
- `docs/adr/0339-query-resource-ownership-and-cache-lifecycles.md`
- `docs/adr/0340-host-neutral-accessibility-action-ingress.md`
- `docs/adr/0341-capability-scoped-ui-handler-contexts.md`
- `docs/adr/0342-frame-local-advanced-elements-and-sealed-node-dispatch.md`
- `docs/adr/0343-placement-owned-virtual-list-windowing.md`
- `docs/adr/0344-view-placements-and-atomic-window-publication.md`

The following mechanism ADRs remain important and are amended by the vNext owner set where their
old public/control-plane vocabulary conflicts:

- `docs/adr/0028-declarative-elements-and-element-state.md` (declarative/composable UI model)
- `docs/adr/0029-text-pipeline-and-atlas-strategy.md` (text shaping/atlas strategy)
- `docs/adr/0030-shape-rendering-and-sdf-semantics.md` (shape semantics over SDF)
- `docs/adr/0032-style-tokens-and-theme-resolution.md` (typed theming and style resolution)
- `docs/adr/0033-semantics-tree-and-accessibility-bridge.md` (semantics tree + A11y bridge boundary)
- `docs/adr/0034-timers-animation-and-redraw-scheduling.md` (timers/animation/scheduling)
- `docs/adr/0035-layout-constraints-and-optional-taffy-integration.md` (layout constraints + optional Flex/Grid)
- `docs/adr/0057-declarative-layout-style-and-flex-semantics.md` (Tailwind-friendly sizing + Flex semantics)
- `docs/adr/0036-observability-tracing-and-ui-inspector-hooks.md` (tracing + inspector hooks)
- `docs/adr/0038-engine-render-hook-and-submission-coordinator.md` (engine integration without queue ownership)

For the full, module-oriented ADR index, see `docs/adr/README.md`.

## Goals

- UI runtime core suitable for large editor-grade applications.
- Docking + tear-off windows (Imgui viewports-style UX).
- Multiple embedded viewports in one window (and across windows).
- WGPU-based rendering pipeline, compatible with future WebGPU/wasm.
- Clear separation between platform (window/events), UI core (tree/layout/input), and renderer (GPU).

## Non-goals (for the first iterations)

- Full accessibility stack.
- Perfect text fidelity/IME on day one.
- Mobile as a first-class target.

## vNext High-Level Layering

1. **Portable kernel**: code-free IDs/data, platform ports, concrete runtime ownership, UI lowering
   and retained mechanisms, and a backend-neutral render contract.
2. **Concrete rendering**: `fret-render-wgpu` owns devices, queues, GPU surfaces, atlases,
   resources, submission, and presentation behind the neutral render contract.
3. **Target hosts**: native and web hosts retain the OS Window or Canvas, translate target events,
   and grant a generational `SurfaceTargetLease`; they neither select nor import wgpu.
4. **Policy and recipes**: headless state machines, design-system-neutral primitives, and recipe
   crates remain outside kernel crates.
5. **Composition**: the taught `fret` facade selects one target host, the default renderer,
   defaults, and optional native-live adapter without owning their implementations.

The concrete renderer still supports both GPU ownership topologies through its advanced injection
contract:

- **Editor-hosted**: Fret creates `wgpu::Instance/Adapter/Device/Queue` and shares `Device/Queue` with the engine.
- **Engine-hosted**: the engine creates `wgpu::Instance/Adapter/Device/Queue` and passes the context to Fret.

In both cases, surface creation must use the same `wgpu::Instance` as the device (see ADR 0010), but
the target host never sees that wgpu object. Surface creation and lifetime are renderer-owned and
bound to a host-retained target lease with explicit release acknowledgement.

## vNext Target Crate Roles

- `fret-core`: stable code-free values.
- `fret-platform`: portable target/service ports.
- `fret-runtime`: application lifecycle, Entity storage, scopes, Resources, Extensions, owners,
  epochs, handlers, Task/Subscription work, and live-code coordination.
- `fret-ui`: Entity/View and RenderOnce lowering plus retained UI mechanisms, concrete UI handler
  contexts, and sealed Window UI publication products integrated with `fret-runtime`.
- `fret-render`: backend-neutral frame, resource, target-lease, capability, result, and render-driver
  contracts.
- `fret-render-wgpu`: concrete GPU implementation.
- `fret-host-winit` and `fret-host-web`: target-specific hosts that depend only on neutral render
  ports; the web host also owns the DOM/ARIA mirror and deterministic full reload.
- `fret-live-subsecond`: optional injected patch-engine adapter.
- `fret-ui-headless`, `fret-ui-primitives`, and recipe crates: reusable state, neutral interaction
  policy, and design-system policy respectively.
- `fret-diag-runtime`: optional diagnostics implementation.
- `fret`: sole taught composition root; `fretboard`: public scaffolding, diagnostics tooling,
  authoritative patch-manifest production, and restart supervision.

### Current U8 partial convergence evidence

The current integration branch has one concrete portable `fret_runtime::Application` owner and no
`UiHost` generic propagation inside `fret-ui`. The former integrated UI bridge package is deleted,
and concrete capability contexts now drive the existing event/action paths. The runtime also owns
generational Entity/Resource/handler/Task/Subscription mechanisms. U8 adds mounted View placement
and render-attempt identity, publication-scoped Entity/Resource dependencies, one runtime Window
head, detached UI candidates, and deferred retirement/shutdown.

This is partial migration evidence, not the final authoring or host contract. The concrete contexts
are not yet `ViewCx::listener`, and retained callbacks plus semantics, accessibility, focus,
dispatch, cache, virtual-list, Query-observer, and interaction-state products remain U9/later
replacement work. `UiTree::publish_window_runtime_snapshots` still refreshes a separate local group
of runtime services rather than participating in the new head. ADR 0344 is partially aligned;
complete Window products, structural epoch rebuild, and target-host wiring remain future work. The
U7-to-U9 state is unpublished and must not be taught as a supported mixed mode.

## Current 0.1 Crate Layout (Migration Inventory)

This list describes the current checkout. ADR 0092 is superseded by ADR 0338 for the target
topology.

- `crates/fret-core`: platform-agnostic core (IDs, geometry, docking model, layout/input contracts).
- `crates/fret-runtime`: concrete `Application` ownership plus portable runtime values and services
  consumed directly by `fret-ui`.
- `crates/fret-app`: app runtime (global services, models/entities, scheduling, command/action dispatch).
- `crates/fret-fonts`: bundled default font assets/profiles for wasm/bootstrap; startup baselines publish package-owned asset identity and resolve it to bytes for renderer injection.
- `crates/fret-platform`: portable platform I/O contracts (clipboard, external drops, file dialogs, open-url).
- `crates/fret-platform-native`: native implementations for `fret-platform` contracts.
- `crates/fret-platform-web`: wasm/browser implementations for `fret-platform`-adjacent services.
- `crates/fret-runner-winit`: winit platform adapter (event mapping, cursor/modifiers/key normalization, canvas binding on web).
- `crates/fret-runner-web`: browser DOM adapter (event translation, RAF scheduling, canvas wiring).
- `crates/fret-render-core`: portable render-facing contract types.
- `crates/fret-render-wgpu`: wgpu renderer implementation (device/bootstrap + pipelines + text/svg).
- `crates/fret-render`: compatibility facade for the default renderer backend.
- `crates/fret-ui`: UI runtime (layout, hit-testing, focus routing, display list builder) integrated
  directly with `fret_runtime::Application`; the former integrated UI bridge package has been
  deleted.
- `crates/fret-launch`: integration glue (desktop now; web/mobile later) that owns presentation/effect draining and drives the frame loop.
- `ecosystem/fret-ui-kit`: component infrastructure (policies, style composition, overlay managers) built on `fret-ui`.
- `ecosystem/fret-ui-shadcn`: shadcn/ui v4 taxonomy surface + recipes built on `fret-ui-kit`.
- `crates/fret-framework`: public facade crate (re-exports).
- `apps/fret-examples`: shared end-to-end harness code (components gallery, docking demos, smoke tests).
- `apps/fret-demo`: native demo binaries (thin shells over `fret-examples`).
- `apps/fret-demo-web`: wasm demo shell (Trunk + `#[wasm_bindgen(start)]`, thin shell over `fret-examples`).
- `apps/fretboard`: dev CLI for running native/web demos and generating starter templates.

## Historical 0.1 Repository Split Direction

This older extraction direction is retained as context, not as the active vNext topology:

- Core repo: `fret` (framework + backends + demos).
- Components repo: `fret-components` (multiple `fret-components-*` crates that depend on `fret-ui` but not on platform/render).

`fret-components` is expected to provide editor-grade UI primitives and patterns, including:

- shadcn-inspired UI primitives/composites,
- tree/inspector/table/command UI patterns,
- optional specialized visualization (charts).

Former backend split direction:

- `fret-platform-native` (desktop), `fret-platform-web` (wasm) under the core repo.
- `fret-render-wgpu` (wgpu/WebGPU) under the core repo.

Current workspace note:

- Today the renderer implementation lives in `crates/fret-render-wgpu`, and `crates/fret-render` is a facade.

See superseded ADR 0037 for history and ADR 0338 for the active target.

## Versioning Notes (Upstream References)

Winit and wgpu evolve quickly, and API changes can make it easy to read the “wrong” source.

- Prefer reading the exact versions used by this workspace (via `Cargo.lock`), or check out matching git tags upstream.
- For convenience, see `docs/repo-ref.md` for pinned local reference checkouts under `repo-ref/`.

## vNext UI Runtime Model: Identity, Lowering, and Code-Free Retention

### Why “retained semantics”

Editor-grade applications are long-lived, complex, and stateful. Even with declarative authoring,
the runtime must
provide retained **semantics**:

- stable widget identity (important for docking, drag state, selection),
- predictable performance via incremental updates and caching,
- easier cross-window coordination.

vNext target:

- `Entity<T>` is the only independently allocated, identity-bearing mutable state handle. A
  renderable `Entity<V>` implements the `View` path; stateless values implement `RenderOnce`.
- Both meet one direct `IntoElement` child contract. A View returns one root; multiple siblings use
  an explicit fragment.
- `Resource` names scoped ambient/shared state at App, Workspace, or Window scope and is not a second
  Entity/Model doctrine.
- Mounted and cached products retain code-free data and stable generational IDs. Patch-domain
  handlers and other code live in owner/epoch registries; frame-local advanced elements are dropped
  before a live-code safe point.

Current 0.1 implementation evidence:

- The runtime substrate is still a retained tree (`UiTree`) that owns layout/hit-test/paint state and invalidation.
- Most new UI authoring is declarative: each frame builds an element tree (`AnyElement` via `ElementContext`) that is
  mounted into `UiTree`, with cross-frame element state externalized by stable identity (ADR 0028).
- Some legacy/low-level surfaces may still be authored directly as retained widgets, but the long-term direction for
  ecosystem components is “declarative-first / declarative-only”.

#### Current 0.1 move-only elements

`AnyElement` carries stable identity (`GlobalElementId`) used for cross-frame state reuse and mounting. As a result,
`AnyElement` is intentionally **move-only** (not `Clone`): cloning an element value and inserting it into multiple
positions in the same element tree would duplicate the same `GlobalElementId`, creating a “multi-parent” graph rather
than a strict tree. This can surface as late-cycle failures during semantics snapshot production (cycle detection),
especially under strict runtime settings.

Reusable UI fragments should be expressed as builders/closures that **rebuild** elements each frame, and repeated
structures should use explicit identity (`cx.keyed(...)`, `cx.named(...)`, stable keys) rather than copying element
values.

### Preserved retained mechanism structure

- The UI is described as a tree with stable identity:
  - retained widgets: `NodeId`,
  - declarative elements: `GlobalElementId` + explicit keys (ADR 0028).
- Each window may be composed from multiple roots (base UI + overlays/popups/modals) with an explicit z-order. (ADR 0011)
  - Roots are layered in the UI runtime and painted in root order.
  - Modal roots can block input from reaching lower roots.
- The runtime maintains:
  - layout state (bounds),
  - event state (hover, focus, capture),
  - optional caching hooks (layout/paint/scene fragments) as an optimization.
- Changes are propagated via **invalidation flags**:
  - `NeedsLayout`
  - `NeedsPaint`
  - `NeedsHitTestRebuild`

### Layout as the source of truth

Fret’s UI runtime uses the rule “**layout writes bounds**”, and both hit-testing and paint follow those bounds.

- Containers position children via an explicit API (e.g. `layout_in(child, rect)`).
- Hit-testing uses the last layout bounds (not last paint).
- Painting children should use stored bounds to stay consistent with scrolling/clipping.

Reference: `docs/adr/0005-retained-ui-tree.md`.

## vNext Runtime: Entity, Resource, Extension, and Work

- `fret-runtime` owns the concrete application container; `Entity<T>` provides typed strong/weak
  identity and mutation through `UpdateCx<T>`.
- App, Workspace, and Window are distinct generational Resource scopes with explicit resolution,
  observation, override invalidation, schema/version metadata, and descendants-first teardown.
- Extensions stage inert contribution graphs, validate before visibility, close and quiesce old
  owners before an infallible snapshot swap, and restart after a destructive-boundary failure.
- Tasks, Subscriptions, handlers, timers, effects, and completions carry owner/epoch origin; stale
  ingress fails closed and patchable work cannot detach.
- Commands/keymap are first-class and routed through focus scopes.

References: ADRs 0334-0336 plus the amended mechanism ADRs 0001, 0020, 0021, 0023, and 0034.

## Docking: Multi-Window, Tear-Off, and Cross-Window Drag

- Docking is app-owned state (global dock manager), not a single-window concern.
- Layout is pure data + explicit operations + versioned persistence (splits, tabs, tear-off roots).
- Multi-window tear-off and cross-window drag are first-class (requires platform window lifecycle + overlays).

References: `docs/adr/0013-docking-ops-and-persistence.md`, `docs/adr/0017-multi-window-display-and-dpi.md`, `docs/adr/0011-overlays-and-multi-root.md`.

## Rendering: Scene/Display List + SDF Quads

- `fret-ui` emits an ordered `Scene`/display list; draw order correctness is guaranteed by contract.
- The renderer may batch only when order is preserved (adjacent batching).
- Rounded rects/borders/shadows evolve behind stable semantics; SDF is an implementation detail.
- Text is handled via opaque `TextBlobId` + metrics boundary.

References: `docs/adr/0002-display-list.md`, `docs/adr/0009-renderer-ordering-and-batching.md`, `docs/adr/0030-shape-rendering-and-sdf-semantics.md`, `docs/adr/0006-text-system.md`, `docs/adr/0029-text-pipeline-and-atlas-strategy.md`.

## vNext Windowing, Targets, and Surfaces

- Each target host owns and retains its OS Window or Canvas; multi-window remains required for
  tear-off docking.
- A backend-neutral, generational `SurfaceTargetLease` grants target-thread raw-handle access while
  the render driver owns the GPU surface and presentation token.
- Target destruction or replacement waits for an exact renderer release acknowledgement. A bounded
  timeout makes the target unavailable and requests native supervised restart or web full reload;
  it never force-drops a target whose raw handle may still be in use.
- The web host owns the adjacent DOM/ARIA accessibility mirror and browser focus/action ingress;
  semantics production and action convergence remain host-neutral UI responsibilities.

References: ADR 0338 and amended ADRs 0010, 0017, 0033, and 0034.

## GPU Resource Handles & Embedded Viewports

- UI code never touches `wgpu` types: it deals only in stable IDs/handles (`ImageId`, `FontId`, `RenderTargetId`, `TextBlobId`).
- The renderer owns GPU resources and resolves handles.
- Hosted or engine viewports are registered as render targets and painted via scene ops.

References: `docs/adr/0004-resource-handles.md`, `docs/adr/0007-viewport-surfaces.md`, `docs/adr/0010-wgpu-context-ownership.md`, `docs/adr/0015-frame-lifecycle-and-submission-order.md`, `docs/adr/0025-viewport-input-forwarding.md`.

## Layout Engine

- Layout stays suitable for editor-grade UI: explicit layout for docking/splits, optional Flex/Grid via a layout engine.
- `fret-core` must remain layout-engine-free; layout engines are implementation details in `fret-ui`/`fret-components-*`.

Reference: `docs/adr/0035-layout-constraints-and-optional-taffy-integration.md`.

## Theme & Styling (shadcn-inspired)

Use typed style tokens and explicit theme resolution instead of a CSS parser; theme content remains app-owned.

Reference: `docs/adr/0032-style-tokens-and-theme-resolution.md`.

## Text Strategy

- Keep a stable text boundary in `fret-core` (metrics + `TextBlobId`), and evolve implementation behind it.

References: `docs/adr/0006-text-system.md`, `docs/adr/0012-keyboard-ime-and-text-input.md`, `docs/adr/0029-text-pipeline-and-atlas-strategy.md`.

## Async & Scheduling

- No hard dependency on a specific async runtime; background work communicates via messages/effects.
- Default scheduling is event-driven (idle when nothing is dirty), with explicit continuous mode when requested.
- `Task` and `Subscription` are owner/epoch bound, support cancellation plus completion
  acknowledgement, and reject late results after owner close or epoch change.
- Code-free side effects are drained centrally in a bounded loop to keep multi-window behavior deterministic.

References: `docs/adr/0001-app-effects.md`, `docs/adr/0008-threading-logging-errors.md`, `docs/adr/0184-execution-and-concurrency-surface-v1.md`, `docs/adr/0034-timers-animation-and-redraw-scheduling.md`.

## Settings & Configuration (settings-ui-inspired)

- Fret provides file-based settings infrastructure (loading/layering/change propagation); schema and UI remain app-owned.

Reference: `docs/adr/0014-settings-and-configuration-files.md`.

## Extension and Component Boundaries

- Extensions contribute scoped Resources, commands, handlers, menus, panels, and other typed
  ExtensionPoints through an inert registrar with no mutable application or host escape hatch.
- Component policy stays in headless/primitives/recipe owners. `fret-ui` owns mechanisms and the
  one lowering contract, not design-system defaults.

References: ADRs 0334, 0335, and 0338. ADRs 0016 and 0037 are historical superseded decisions.

## Next Reading

- Roadmap and current status markers: `docs/roadmap.md`
- Module-oriented ADR index: `docs/adr/README.md`
- Pinned upstream references: `docs/repo-ref.md`
- Active vNext plan: `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`
- Active vNext ADRs: `docs/adr/0334-public-authoring-and-element-lowering-v2.md` through
  `docs/adr/0338-vnext-crate-topology-and-host-boundaries.md`
- Preserved mechanism index: `docs/golden-architecture.md`
