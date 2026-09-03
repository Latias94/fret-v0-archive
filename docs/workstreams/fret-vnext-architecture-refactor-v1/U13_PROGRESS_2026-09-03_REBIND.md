# U13 Native Rebind Custody Progress — 2026-09-03

Status: In progress

Authoritative unit:
`docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md` (`U13`)

Implementation baseline:
`73ffc26338 feat(host): support acknowledged surface rebind`

Preceding progress evidence:
[`U13_PROGRESS_2026-09-03_FAILURE_CUSTODY.md`](U13_PROGRESS_2026-09-03_FAILURE_CUSTODY.md)

## Boundary proved by this checkpoint

`NativeRenderDriver::rebind` now exposes the same-target rebind transaction only after the renderer
has returned an exact `SurfaceReleaseDisposition::Rebind` acknowledgement. The driver obtains a
fresh target-thread lease and binds the injected backend through the existing coordinator; it does
not reuse the released binding or bypass the target owner.

- The logical `SurfaceTargetId` and `SurfaceTargetGeneration` remain stable across the rebind.
- The fresh lease advances `SurfaceBindingGeneration`, so frames carrying the released coordinates
  fail closed as stale while the new coordinates render and present normally.
- A backend bind rejection aborts the unaccepted lease, leaves the acknowledged release state
  intact, and permits a later retry without dropping the target.
- A backend bind panic remains quarantined: release state is not reset, the target cannot be
  dropped, and the API returns typed `BindPanicked` custody instead of claiming success.
- Rebind before acknowledgement and rebind after a `CloseTarget` acknowledgement are rejected by
  the driver state machine.

The test backend counts surface creation calls and can independently inject rejection or panic on
the second bind, making the generation and custody assertions deterministic without adding a
renderer dependency to the native host.

## Observed gates

Toolchain/profile: `rustc 1.92.0 (ded5c06cf 2025-12-08)`, `cargo 1.92.0`, `cargo-nextest 0.9.115`;
default native features; headless opaque target contract tests; injected backend.

- `cargo nextest run -j 1 -p fret-host-winit --no-fail-fast`: 72/72 passed across 13 binaries.
- `cargo nextest run -j 1 -p fret-host-winit --test render_driver_boundary`: 12/12 passed,
  including the acknowledged rebind, retry, stale-coordinate, and panic-custody cases.
- `cargo check -j 1 -p fret-host-winit --tests`: passed.
- `cargo clippy -j 1 -p fret-host-winit --all-targets -- -D warnings`: passed.
- `RUSTDOCFLAGS='-D warnings' cargo doc -j 1 -p fret-host-winit --no-deps`: passed.
- `cargo fmt --all -- --check` and `git diff --check`: passed.

## Explicit residuals

U13 remains open. This checkpoint proves the host render-driver transaction, not the full product
journey. It does not yet prove:

- a real-wgpu backend successfully recreating a surface/device after device loss;
- lifecycle/event-loop orchestration that converts `RebindRequired` into release, rebind, and a
  new committed frame on the same OS Window;
- duplicate/stale rebind acknowledgements through the real display-backed owner;
- remaining native event/service producers, dynamic public Windows, or supervised restart.

The existing display failure-custody smoke remains intentionally narrow: it verifies that a
`RebindRequired` failure retains the Window and binding while recovery is requested, and does not
claim that this driver-level rebind transaction has already been integrated into that path.
