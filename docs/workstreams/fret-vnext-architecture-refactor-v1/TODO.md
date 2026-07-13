# Fret vNext Architecture Refactor v1 - TODO

Status: Active

Last updated: 2026-07-13

Plan: `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`

Only this file records unit progress. A checked unit requires its test scenarios and applicable
Verification Contract gates to have observed results in `EVIDENCE_AND_GATES.md`.

- [x] **U1 - Freeze vNext contracts and active truth**
- [ ] **U2 - Lock baselines, package roles, and migration gates** (in progress: static suites pass; both immutable baseline bindings and the clean awake-display campaign remain)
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

- Classify every workspace package as keep, merge, delete, support, app, or tooling and name its
  unique vNext owner.
- Freeze the existing mechanism behavior and performance oracle commands before runtime mutation.
- Add target-topology and portable-profile checks for the ADR 0338 dependency graph.
- Add a monotonic old-surface allowance that can shrink during migration but cannot grow.
- Wire the new gates into the repository's normal CI/check entry points without claiming target
  crates already exist.
- After the U1/U2 foundation commit, bind both the legacy-surface ledger and mechanism oracle
  manifest to that immutable SHA, then execute their initial comparisons against the pre-vNext
  ancestor.
- Run the four-corpus supervised-restart campaign only with a clean committed worktree and an awake
  native display; retain every raw outcome and leave U2 open if any attempt is right-censored.
