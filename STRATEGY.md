---
name: Fret
last_updated: 2026-10-29
---

# Fret Strategy

## Target problem

Rust teams building desktop productivity tools and editor-grade workbenches need responsive text/input, dense data views, overlays, docking, multiple Windows, accessibility, and embedded GPU content without assembling those foundations themselves.
Fret has useful mechanisms but has not yet proven a coherent independent framework product.
General-purpose leadership is a hypothesis, not a claim supported by repository size or component count.

## Our approach

Prove one real workbench through the new runtime, actual wgpu host, and ordinary authoring surface before broad migration.
Preserve characterized behavior and lifecycle safety while replacing interfaces, physical publication storage, scene representations, and cache/batch algorithms when evidence supports the change.
There is no pre-release compatibility obligation to the 0.1 generation.

The target is a complete logical Window publication over reusable code-free products, followed by one ordered mixed-content scene pipeline with compact primitive batches and local effect passes.
Full-frame assembly/upload is allowed when cheaper; fully persistent GPU geometry must earn its complexity through measurement.
ADRs 0334-0344 retain their owning contracts; ADR 0345 owns the cross-layer incremental execution amendment.

The active execution authority remains `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`.
U26-U29 establish baseline, product reuse, batching, and a product-investment decision before broad consumer migration.
The independent registry V1-to-V2 plan activates after U17; earlier source/package experiments provide design feedback without claiming registry independence.

## Who it is for

The initial audience is Rust application teams shipping editor-grade workbenches on native desktop and web.
A second orthogonal external application is required before broadening the general-purpose claim.

## Key metrics

- **Local work:** hold a changed visible region fixed while increasing untouched mounted content; measure publication scanning, cloning, mounting, validation, and scene work separately.
- **Interaction quality:** text/IME, focus, selection, scrolling, overlays, accessibility, and multi-Window behavior remain correct under the new implementation.
- **Total frame cost:** the active plan's frozen U26 protocol measures stage timings, p50/p95/p99/max, copied/uploaded bytes, batch counts, resource lifetime, and diagnostics-off overhead. Cache-hit counts and zero FlatCompat alone are not success.
- **Ordinary authoring:** dynamic Entity children, Resources, Task/Subscription work, and third-party Extensions require no raw owner/host/publication workaround. Cold-author friction is recorded before maintainer assistance.
- **Lifecycle safety:** exact owner/generation admission, code-free retention, cancellation acknowledgement, Extension close, atomic publication, target release, and restart/reload pass deterministic failure cases.
- **Independent consumption:** package archives and later registry-only releases build a separately maintained workbench; source, package, and registry evidence remain distinct.
- **Maintenance cost:** one owner per hard contract, one public authoring model, bounded caches, no migration compatibility product, and fewer unproven mechanisms.

## Tracks

### Measured editor kernel

U26 composes a small actual-GPU workbench and freezes its workload before optimization.
U27 removes unchanged physical-node reconstruction and repeated full-phase audits without weakening safety.
U28 establishes compact primitive execution and equivalent batching; U18 closes complete scene coverage, resource ownership, and real-host integration.
U29 must record Continue before U16/U21 broad migration; a failed checkpoint causes simplification or narrower scope.

### Coherent authoring and lifecycle

Retain Entity/View/RenderOnce/IntoElement, capability-specific contexts, scoped Resources, attributable Extensions, and owned asynchronous work as the current authoring baseline.
Accepted interfaces may change when a concrete consumer failure and revised owning ADR justify it.
Private proof machinery must not become ordinary author ceremony or an unbounded per-event cost.

### Native and browser product paths

Finish actual native wgpu composition, public startup, input/services, multi-Window operations, and supervised rebuild/restart.
Keep browser target isolation and shared semantics checked throughout; prove actual Canvas, input/IME, DOM/ARIA accessibility, and full reload before claiming browser completion.
Native benchmarks do not substitute for browser runtime evidence.

### Migration and coherent release

Only after U24a and U29, migrate the journey-backed cohort, extract valuable behavior from deferred packages, and delete the superseded API/host/aggregate generation.
U24b validates the final package graph before U17 publishes the exact-version cohort.
The existing external plan then owns the real registry V1-to-V2 upgrade, platform matrix, evaluator independence, and final positioning decision.

### Deferred in-process patching

V1 ships supervised native restart and web full reload.
Patch-manifest production, conditional all-Window reconstruction, Subsecond integration, and comparative patch disposition are deferred post-V1 and are not publication dependencies.
Record this as deferred/not evaluated; do not call it a completed disabled disposition.
ADR 0337's stronger safety and performance requirements remain prerequisites for any future enablement.
Ordinary Extension departure that intersects retained UI still requests restart before Closing.
Owner/epoch accounting, code-free products, quiescence, migration-codec custody, and lifecycle census remain required without hotpatch.

## Milestones and release gates

The first investment checkpoint is U29's measured workbench and cold-author decision, not a calendar date or a completed crate checklist.
Its cost protocol and decision budgets live in the active plan; strategy does not duplicate thresholds.
The registry validation window starts only after the actual U17 V1 handoff and is bounded by the external plan.

V1 release requires one ordinary authoring model; exact lifecycle/target safety; complete mixed-content scene semantics; measured update/render costs; native and browser journeys; supervised restart/full reload; package-isolated cold authors; coherent docs/scaffolds; and deletion of the unsupported old generation.
Unexecuted required platform gates remain missing evidence.
No in-process patch profile or patch evaluation is required for V1.

## Not working on

- Compatibility facades, aliases, or a second public authoring/prelude generation.
- Broad chart, Material, AI, node-editor, or component-family redesign before the workbench checkpoint.
- A general render-graph scheduler, universal persistent GPU allocator, or alternative backend without measured need.
- Compiler-like scripts that infer Rust safety, ownership, receiver types, call graphs, or ABI provenance.
- Market leadership claims based solely on tests, internal demonstrations, or comparison with unmatched GPUI workloads.

## Positioning

Fret is an experimental GPU-first Rust UI framework converging on a measured editor-workbench kernel, portable host boundaries, and independently verified application authoring.
