---
name: Fret
last_updated: 2026-07-30
---

# Fret Strategy

## Target problem

Rust teams building desktop-first productivity and editor-grade applications need GPU-native UI foundations that can scale from ordinary app screens to docking, multi-window workflows, rich text, and embedded viewports. Fret has substantial mechanisms, but its public release path, authoring contract, and separately maintained, independently versioned consumer evidence are not yet coherent enough for teams to adopt it as a general-purpose framework.

## Our approach

Converge first on one small vNext authoring language and one owner for every hard lifecycle and
platform contract, then prove that generation through separately maintained, published-crate-only
consumers. Preserve Fret's characterized GPU, layout, input, focus, text, semantics, docking,
renderer, and diagnostics mechanisms; replace the competing authoring, state, extension, host, and
live-code doctrines around them instead of publishing another compatibility layer.

The active execution authority is
`docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`. The existing external
workbench plan remains the downstream authority for the real V1-to-V2 upgrade, platform and
performance matrix, evaluator governance, and final product-positioning decision after one coherent
vNext V1 exists.

## Who it's for

**Primary:** Rust application teams building desktop productivity tools and editor-grade workbenches - they are hiring Fret to ship GPU-native native/web interfaces without building text, focus, overlays, docking, rendering, and diagnostics foundations themselves.

## Key metrics

- **Contract coherence** - Authoring, state, extension, code lifetime, patching, rendering, hosts,
  and package topology each have exactly one active ADR owner; supersession is bidirectional and
  implementation state is never inferred from plan text.
- **Authoring density** - First-hour, stateful-child, workspace, table, and editor-binding probes
  use the 12-name vNext control plane with no unexplained wrapper, derive, host generic, ID, raw
  context, or conversion ceremony beyond pinned GPUI equivalents.
- **Lifecycle safety** - Every code-bearing value is owner/epoch classified; Extension close,
  Task/Subscription quiescence, retained code-free zones, mode-neutral recovery safe points,
  stale-origin rejection, supervised restart, and the mandatory disposition for the optional
  in-process patch transaction pass their independent deterministic failure-injection gates.
- **Mechanism preservation** - Existing focus, input, layout, text, semantics, docking, renderer,
  and diagnostics behavior remains green; warmed 10k identity operations perform no hidden
  membership repair scan and supported renderer frames avoid normal `FlatCompat` fallback.
- **Published-consumer closure** - A separate consumer repository builds from crates.io without path, Git, workspace, or patch dependencies; measured in that repository's CI.
- **Public release health** - One exact-version vNext release wave has zero internal dependency or
  mixed-generation issues, taught entry crates build on docs.rs, and every public scaffold builds
  against the released versions; measured by release CI and registry records.
- **Real-workbench completion** - The external workbench turns a versioned project snapshot and checklist into a persisted release-readiness report through editing, asynchronous validation, table triage, settings, docking, commands, and accessibility semantics; measured by its diagnostics suite.
- **Upgrade and authoring cost** - One cold registry-version upgrade stays within the fixed time, call-site, build-regression, and unresolved-friction budgets in the active plan, with zero raw framework seams in ordinary application modules; measured in the consumer evidence ledger.
- **Runtime evidence** - Native and browser platform runs publish p50, p95, maximum frame time, worst-frame attribution, and platform-specific failures; measured from diagnostics bundles on named reference environments.

## Tracks

### Contract and ownership convergence

Freeze Entity/View/RenderOnce/IntoElement, scoped Resources, transactional Extensions, code
ownership, live-code transactions, and target-host/render boundaries in ADRs 0334-0344. Keep target
contracts explicit about `Not implemented` state until code evidence exists.

_Why it serves the approach:_ External evidence against an interface already selected for deletion
would validate the wrong framework generation.

### Runtime and authoring replacement

Replace Model/LocalState/Global, Plugin/installers, UiHost propagation, app-driver assembly, and
multiple child conversion paths with typed Entity identity, scoped Resource state, transactional
Extension contribution graphs, capability-specific contexts, and one element lowering path.

_Why it serves the approach:_ A small vocabulary matters only when it is backed by complete identity,
observation, lifetime, extension, and composition semantics rather than aliases over the old model.

### Portable hosts, rendering, and live code

Keep hosts dependent on backend-neutral render ports, make target lifetime generational and
acknowledged, isolate wgpu in renderer composition, own browser accessibility in the web host, and
give supervised native restart plus web full reload a mode-neutral recovery coordinator that does
not depend on patch manifests. Place Subsecond behind a separate runtime patch coordinator and the
external supervisor. Never claim in-process code rollback or transactional wasm behavior that the
engine cannot provide.

_Why it serves the approach:_ Target isolation and explicit points of no return are prerequisites for
both renderer extensibility and a trustworthy edit-observe loop.

### Migration, deletion, and coherent release

Migrate the workspace in dependency waves, preserve characterized behavior, shrink the old-surface
allowance monotonically, delete the old API/crate generation, and publish every retained public
crate as one exact-version vNext wave.

_Why it serves the approach:_ A permanent dual architecture or mixed release graph would erase the
ergonomic and ownership gains of the refactor.

### External workbench validation

Run packaged cold-author, real native startup/restart, and third-party Extension preflight before
broad migration or in-process disposition work. Freeze journey-backed release roots, derive their closure
from Cargo metadata, then publish the first coherent registry vNext release as external V1. Use the
separate workbench for the later real V1-to-V2 upgrade and final platform, performance, governance,
and positioning decision.

_Why it serves the approach:_ Independent applications expose packaging, composition, upgrade, and
maintenance costs that in-repo harnesses cannot prove.

## Milestones

- **Contract freeze** - ADRs 0334-0344, coherence proof, supersession graph, behavior baselines, and
  package disposition agree before runtime mutation.
- **Coherent vNext V1** - The old generation is deleted, all verification gates pass, and one exact
  release wave is consumed independently from crates.io.
- **External V1-to-V2 decision** - The external workbench determines whether the editor-grade claim
  is supportable; a separate orthogonal consumer is still required before promoting the broader
  general-purpose claim beyond experimental.

## Release gates

The first vNext release requires:

- exactly one public Entity/View/Element authoring model;
- no Window-retained arbitrary typed state or user callbacks outside owned registries;
- complete atomic Window products with deterministic replacement and shutdown;
- supervised restart, with Subsecond enabled only after the stronger transaction contract is proven;
- real native and web hosts over backend-neutral render ownership;
- no taught or published legacy facade, bootstrap, launch, framework, app, or UI-kit aggregate;
- compile-checked public documentation and generated scaffolds;
- an independent consumer covering stateful children, async work, overlay/dialog, large data,
  docking, IME, and third-party Extension ownership;
- worst-frame and incremental-upload evidence for the editor-grade path.

Until these gates close, do not expand Plot/chart, Material, AI, node-editor, component-family, or
other application-layer breadth except where compilation or behavior-preserving migration requires
it. Existing mechanisms and tests remain evidence; they are not permission to reopen old roadmaps.

## Not working on

- Source or semantic compatibility with the 0.1 authoring, Model/Global, Plugin, installer, driver,
  host-generic, or aggregate-crate surfaces.
- Plot/chart, Material, AI, node-graph, editor, or component-family redesign beyond the minimum
  compile and behavior-preserving vNext migration.
- Replacing proven frame, layout, focus, input, text, paint, semantics, docking, or renderer
  algorithms merely because their owner or call path changes.
- Wider patch domains, body-only reuse, transactional wasm patching, or Subsecond unload/rollback
  guarantees before separate evidence proves them.
- Adding micro-ADRs for local implementation choices; new ADRs are reserved for hard-to-change cross-crate contracts.

## Marketing

**One-liner:** Fret is an experimental GPU-first Rust application UI framework converging on a
small, typed, live-code-safe vNext architecture before independent registry validation.

**Key message:** The mechanisms are real and worth preserving; framework value is not treated as
proven until one coherent vNext generation closes authoring, lifecycle, release, external
consumption, upgrade, platform, and performance gates.
