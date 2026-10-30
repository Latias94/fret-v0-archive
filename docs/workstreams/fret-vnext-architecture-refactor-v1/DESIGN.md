# Fret vNext Architecture Refactor v1 - Design

Status: Active execution lane

Last updated: 2026-10-30

## Authority and purpose

The sole execution plan remains `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`.
This lane continues the existing vNext work; it does not reopen historical renderer/UI lanes.
The October reassessment changes the next work from ownership-only migration to measured end-to-end publication and rendering.
The target contract is ADR 0345 together with the amended ADRs 0009/0088/0116/0327/0336/0344.

## Scope

- Keep one Entity/View/RenderOnce authoring model, scoped Resources, and exact code/target lifetime ownership.
- Replace expensive physical publication/caching/scene algorithms while retaining characterized text/input/focus/accessibility/compositing outcomes.
- Prove an actual native wgpu workbench, CPU work locality, equivalent batching, memory bounds, and ordinary authoring before broad migration.
- Complete browser behavior and package-isolated native/web journeys before release.
- Delete the old generation and publish only the journey-backed cohort after the final package proof.

GPU-wide persistence is not a target by itself.
The chosen design reuses code-free CPU products and submits one complete ordered scene; compact full assembly/upload remains valid.
Detailed mechanism alternatives and invariants live in ADR 0345, not in a second lane-local specification.

## Dependency modernization and modularization

Major-version dependency upgrades, required Fret API breaks, and responsibility-based module splits are authorized within this fearless refactor.
Existing ADRs, especially ADR 0345, and the plan's Verification Contract remain authoritative.

- First capture an actual-GPU U26 baseline on the pinned current dependency graph.
  Use its fixed measurement tuple and protocol; vary only the source/lockfile edits required by one dependency migration.
  Keep dependency migration and optimization in separate units and comparisons; archive both tuples, then pin the accepted graph before measuring further optimization.
  Characterize a required toolchain change separately or begin a new campaign with explicit attribution limits.
- Select each upgrade for a stated correctness, platform, maintenance, or measured-cost reason; do not chase `latest`.
  Prioritize wgpu patch upgrades.
  Treat winit beta adoption and substantial taffy/parley layout or text semantic changes as separate units, each with its own behavior evidence.
- Split modules by frame ownership, publication, scene, and backend execution under the existing ADR owners.
  Each split names the state owner, boundary handoff, and focused behavior gate; file size alone does not define a boundary.
  Migrate consumers and delete superseded implementation at cutover; add no new facade, compatibility layer, or parallel ownership path.
  Proof scripts remain orchestration/data checks, never a Rust semantic or provenance compiler.

Required receipts are in [EVIDENCE_AND_GATES.md](EVIDENCE_AND_GATES.md#dependency-modernization-and-modularization-gates).

## Safety and deferred work

In-process patching is deferred/not evaluated for V1.
U25/U10b/U11b require a separately scheduled post-V1 follow-on; the current lane does not implement them merely to obtain a disabled verdict.
Ordinary Extension/Window teardown, code-free retention, cancellation, incomplete inventory, exact current membership, and target release remain mandatory.
Retained-UI Extension departure continues to request restart before Closing.

Broader component/domain work, a general render DAG, and a persistent GPU allocator remain outside the next slices.
Existing old-generation packages are migration inputs, not new policy owners.

## Assumptions and first executable work

The dated source assessment and its confidence/limit table are in `docs/audits/rendering-architecture-reassessment-2026-10.md`.
The initial U9a/U8a/U9c/U10a/U12 completion evidence remains valid at its original scope.
It does not imply U27 physical locality or U18 actual mixed-scene integration.

U26 is the next new unit: establish a real-wgpu Window through the new host, add whole-frame work counters, and freeze the measurement protocol before tuning.
Continue minimum U13/U11a/public composition work needed by that probe and the ordinary startup journey.
U27/U28 then use that evidence; U29 blocks broad migration until the product checkpoint passes.

The 2026-10-30 structural run and default-environment characterization narrow the immediate order:
finish the kernel Theme/font ownership and invalidation path before choosing U27 shared storage.
Current ordinary layout creates legacy observation indexes that force the verified full-root
fallback. Clearing those indexes or declaring numeric IDs sufficient would lose the contract;
replace their owner and notification path, then repeat eligibility and physical-work observations.
The scoped capture foundation and owned portable font-tag value now establish the replacement's
data ownership and exact Resource identity. The ordinary published phases, dependency delivery
and cache validation still use their legacy path; these foundations do not admit local sharing.

## Evidence rules

Each landed slice names its source revision, runnable workload, focused gate, and residual limitations.
Source observations, historical passing tests, newly executed tests, GPU measurements, and product claims are separate evidence classes.
Proof scripts orchestrate tools and validate data; Rust owns type/lifetime/behavior proofs.
Current state belongs in TODO/MILESTONES; commands and immutable evidence anchors belong in EVIDENCE_AND_GATES.
