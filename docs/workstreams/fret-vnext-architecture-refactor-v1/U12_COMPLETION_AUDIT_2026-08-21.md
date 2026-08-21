# U12 Completion Audit — 2026-08-21

Status: Complete

Authoritative unit:
`docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md` (`U12`)

Implementation baseline: `eb194767c4`

## Decision

U12 is complete for the backend-neutral render boundary. `fret-render` is now the owning
contract crate for frame consumption, surface-target leases, presentation tickets, renderer
capabilities, resource/service ports, asynchronous backend bootstrap, and release acknowledgement.
`fret-render-wgpu` implements that contract without making hosts name wgpu or winit types. Its
surface-compatible bootstrap creates the candidate surface under the target-thread callback,
retains the exact lease while adapter/device selection awaits, and transfers the selected surface
into the bound backend. The old `fret-render-core` remains isolated as planned and is not deleted
until U23.

The completion boundary is intentionally narrower than U13, U18, and U19. This unit proves the
portable target/presentation protocol and a concrete adapter; it does not claim a native event
loop, a browser Canvas journey, first-frame delivery, or render-class FlatCompat closure.

## Scenario closure

| Scenario | Current implementation and proof | Result |
| --- | --- | --- |
| 1. Backend-neutral contract and alternate renderer | `fret-render` owns `RenderFrame`, `SurfaceTargetOwner`/`SurfaceTargetLease`, `PresentationTicket`, capability/error types, release dispositions, `RenderServicePort` (UI/effects/images/fonts), and the lease-dominated `RenderBackendBootstrap` protocol. The mock contract tests consume the complete API without wgpu or platform dependencies, including pending bootstrap custody. | Complete |
| 2. Host-facing target/presentation boundary | Raw window-handle access is callback-scoped behind a non-`Send`/`Sync` target-thread token. Target, target-generation, binding-generation, and metrics-revision coordinates are checked independently; stale or mismatched operations fail closed. | Complete |
| 3. Concrete wgpu adapter without host coupling | `fret-render-wgpu` implements the unsafe `RenderBackend` contract and `WgpuBackendBootstrap`. Adapter selection uses `compatible_surface: Some(&surface)` while the target lease is retained; the resulting surface is consumed by `WgpuBackend` on bind. Adapter tests select the backend through a generic host-shaped composition without importing winit or web host policy. | Complete |
| 4. Release acknowledgement and lifetime custody | A bound target cannot be recreated or dropped before an exact release acknowledgement. Preflight rejection returns the original move-only ticket; timeout/backend panic quarantines the binding and requests the declared recovery action; acknowledgement carries exact coordinates and disposition. | Complete |
| 5. Dependency/topology boundary | Workspace manifests and topology ledgers move concrete consumers to `fret-render-wgpu`. The render-contract workspace gate rejects direct `fret-render-core` consumers; `cargo tree -i fret-render-core --workspace --depth 1` reports no reverse consumer, leaving the old crate isolated until U23. | Complete |
| 6. Existing renderer/conformance preservation | Existing `fret-render-wgpu` conformance, text, atlas, upload, GPU-resource, and wasm checks remain green after the contract move. | Complete |

## Observed gates

- `cargo nextest run -j 1 -p fret-render`: 24/24 passed.
- `cargo nextest run -j 1 -p fret-render-wgpu`: 368/368 passed.
- Combined package run: 392/392 passed.
- `cargo check -j 1 -p fret-render -p fret-render-wgpu`: passed.
- `cargo check -j 1 --workspace`: passed.
- `cargo check -j 1 -p fret-render --target wasm32-unknown-unknown`: passed.
- `cargo check -j 1 -p fret-render-wgpu --target wasm32-unknown-unknown`: passed.
- `cargo clippy -j 1 -p fret-render -p fret-render-wgpu --all-targets -- -D warnings`: passed.
- `cargo fmt --package fret-render --package fret-render-wgpu -- --check`: passed.
- `git diff --check`: passed after the implementation commit.
- `python3 tools/test_vnext_topology_workspace.py`: 12/12 passed.
- `python3 tools/test_vnext_topology_ledger.py`: 20/20 passed.
- `python3 tools/check_consumption_profiles.py`: passed.
- `python3 tools/check_adr_supersession.py`: passed.
- `python3 tools/check_vnext_topology.py`: passed.
- `python3 tools/check_layering.py`: passed.

The full workspace nextest run was also attempted after rebuilding the local incremental cache.
It started 13,021 tests across 736 binaries and reached 754 passed, 1 failed, and 4 skipped before
remaining tests were cancelled. The failure is the untouched
`fret-chart::declarative::panel::tests::chart_canvas_panel_data_zoom_slider_clamps_and_never_inverts_on_declarative_path`
test (`ecosystem/fret-chart/src/declarative/panel.rs:4869`), and an isolated rerun reproduces the
same failure. It is recorded as an existing workspace baseline issue, not as a U12 contract
failure; U12 package and adapter gates remain green.

## Explicit residual boundaries

- U13 owns the native host event loop, target-thread scheduling, first-frame acknowledgement, and
  real OS-window lifecycle.
- U19 owns the browser Canvas/full-reload journey and DOM/host integration.
- U18 owns per-render-class normal `FlatCompat` closure and performance evidence.
- U11a/U10a own supervised process restart and mode-neutral recovery handoff; this unit only emits
  the typed release/recovery dispositions that those hosts consume.
- U23 owns deletion of the isolated `fret-render-core` crate after all reverse dependencies reach
  zero.
- The backend bootstrap intentionally stops at a ready, bound renderer. U13/U19 still own host
  scheduling, first-frame delivery, resize/event-loop integration, and native/browser journeys.
- The existing raw owner-crate `ExtensionTransaction` misuse panics and the broader public facade
  ergonomics remain separate U15a/U15b work; they are not hidden by this renderer boundary.
