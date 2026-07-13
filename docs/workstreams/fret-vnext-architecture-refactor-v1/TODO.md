# Fret vNext Architecture Refactor v1 - TODO

Status: Active

Last updated: 2026-07-13

Plan: `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`

Only this file records unit progress. A checked unit requires its test scenarios and applicable
Verification Contract gates to have observed results in `EVIDENCE_AND_GATES.md`.

- [x] **U1 - Freeze vNext contracts and active truth**
- [x] **U2 - Lock baselines, package roles, and migration gates**
- [x] **U3 - Establish concrete runtime and epoch ownership**
- [ ] **U4 - Implement scoped Resources**
- [ ] **U5 - Implement transactional Extensions**
- [ ] **U6 - Make Task and Subscription quiescent**
- [ ] **U7 - Remove UiHost propagation and merge UI integration**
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

## Current slice

- Implement U4 scoped App, Workspace, and Window Resource owners without widening Entity into
  ambient state.
- Give Resource slots stable explicit identity; keep `TypeId` epoch-local and out of snapshots,
  diagnostics correlation, and cross-epoch matching.
- Implement nearest-scope lookup, observation, Window-to-Workspace reattachment, and deterministic
  invalidation of only affected consumers.
- Define code-free versioned snapshots and migration registries that serialize under the old epoch,
  drop typed state before zero, and restore only through new-epoch code.
- Close U4 with scope, observation, migration, stale-generation, panic, and wrong-schema tests plus
  the cumulative U3 runtime, ADR, layering, surface, mechanism, fmt, and clippy gates.
