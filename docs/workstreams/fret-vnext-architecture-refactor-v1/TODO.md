# Fret vNext Architecture Refactor v1 - TODO

Status: Active

Last updated: 2026-07-18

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
  separate checkpoint commit rather than growing the old-surface allowance.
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
  receiver fencing are proven.
- U8 remains open. Production event ingress and Window Subscription authoring remain incomplete:
  the safe typed `ViewCx` declaration and real native/web source
  adapters must consume the implemented internal reconciliation/activation contract. Structural
  epoch rebuild is explicitly U10 acceptance rather than an overloaded U8 API. Complete
  publication products, final facade/consumer migration, and the R29 author-journey scorecard also
  remain. U9 still owns the exhaustive code-free
  retained-product and scan-free proof; later units still own renderers, hosts, and the live-code
  coordinator.
