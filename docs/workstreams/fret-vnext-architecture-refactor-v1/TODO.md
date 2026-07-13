# Fret vNext Architecture Refactor v1 - TODO

Status: Active

Last updated: 2026-07-13

Plan: `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`

Only this file records unit progress. A checked unit requires its test scenarios and applicable
Verification Contract gates to have observed results in `EVIDENCE_AND_GATES.md`.

- [x] **U1 - Freeze vNext contracts and active truth**
- [x] **U2 - Lock baselines, package roles, and migration gates**
- [x] **U3 - Establish concrete runtime and epoch ownership**
- [x] **U4 - Implement scoped Resources**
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

- Implement U5 inert Extension manifests, typed ExtensionPoints, provider declarations, and a
  complete staged contribution graph without exposing mutable live Application state.
- Validate dependencies, cycles, identity conflicts, Resource ownership, contribution cardinality,
  and deterministic ordering before any live revision changes.
- Narrow attributed Resource provision to the Extension transaction commit path while preserving
  U4's explicit rejected-value ownership and provider/epoch attribution.
- Make fresh install, replacement, uninstall, and cascade visibility one prevalidated graph swap;
  destructive close failures must retain poison/restart evidence rather than claim rollback.
- Close U5 with graph fingerprint, conflict, dependency, ordering, staging-capability, replacement,
  teardown-failure, ADR, boundary, surface, fmt, clippy, and cumulative runtime gates.
