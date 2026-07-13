# Fret vNext Architecture Refactor v1 - TODO

Status: Active

Last updated: 2026-07-13

Plan: `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`

Only this file records unit progress. A checked unit requires its test scenarios and applicable
Verification Contract gates to have observed results in `EVIDENCE_AND_GATES.md`.

- [x] **U1 - Freeze vNext contracts and active truth**
- [x] **U2 - Lock baselines, package roles, and migration gates**
- [ ] **U3 - Establish concrete runtime and epoch ownership**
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

- Make `fret-runtime` the sole vNext application container without depending on or forwarding the
  pre-vNext application implementation.
- Add generational owner identity, checked `CodeEpoch`, scoped owner state, active-code leases, and
  census diagnostics by owner, epoch, and carrier category.
- Add typed `Entity<T>` strong/weak identity with targeted mutation, observation, stale-generation
  rejection, and deterministic last-strong release.
- Add the epoch-owned handler registry and prove that stale queued `HandlerId` values cannot invoke
  a replacement handler in a reused slot.
- Close U3 with focused runtime lifecycle tests plus layering, surface, mechanism, fmt, clippy, and
  workspace regression gates; keep physical deletion of the pre-vNext application crate reserved
  for U23.
