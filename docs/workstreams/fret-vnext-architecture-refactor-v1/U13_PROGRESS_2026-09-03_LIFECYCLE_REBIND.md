# U13 Native Lifecycle Rebind Progress — 2026-09-03

Status: In progress

Authoritative unit:
`docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md` (`U13`)

Implementation baseline:
`cac8031bbe feat(host): orchestrate native surface rebind`

Preceding progress evidence:
[`U13_PROGRESS_2026-09-03_REBIND.md`](U13_PROGRESS_2026-09-03_REBIND.md)

## Boundary proved by this checkpoint

The native lifecycle now consumes the renderer's `RebindRequired` classification as a distinct,
non-recovery frame outcome. For the exact admitted Window it starts a
`SurfaceReleaseDisposition::Rebind` transaction, waits for the renderer acknowledgement, obtains a
fresh binding through `NativeRenderDriver::rebind`, and requests another redraw for the same OS
Window. The lifecycle Window, native registry binding, and logical target identity remain live
through the transaction; a successful rebind advances only the renderer binding generation.

- A render failure classified as `RebindRequired` does not set sticky runtime recovery and does not
  manufacture a presented frame.
- Rebind begins only for the current `LifecycleWindowId` and matching `NativeWindowBinding`.
  Release timeout, an unexpected acknowledgement, a failed rebind, or a port access panic enters
  the existing fail-closed recovery path.
- The frame driver increments its attempted-frame sequence after the failed turn, so the first
  frame after rebind cannot reuse the failed frame identity.
- Native size/scale events arriving while release is pending are copied into one bounded,
  latest-value slot. The newest metrics are applied only after the exact release acknowledgement
  and fresh binding, then enter the next lifecycle frame; the old renderer binding is never mutated
  after release starts.
- The real display-backed smoke injects one `RebindRequired` render failure on the second frame.
  It observes two surface creations, three render attempts, two committed presents, one rebind
  release followed by one close release, and no runtime recovery. The same OS Window and binding
  remain present between the acknowledged rebind and the next redraw.
- Normal close and release-timeout custody remain separate display modes, so successful rebind does
  not weaken the no-false-`Released` timeout boundary.

## Observed gates

Toolchain/profile: `rustc 1.92.0 (ded5c06cf 2025-12-08)`, `cargo 1.92.0`,
`cargo-nextest 0.9.115`, `aarch64-apple-darwin`; default native features; real macOS display with
an injected backend; no diagnostics feature override.

- `FRET_RUN_DISPLAY_SMOKE=device-loss cargo test -j 1 -p fret-host-winit --test hidden_window_smoke`:
  passed (`renders=3`, `presents=2`, `release_polls=4`, `window_retained=true`,
  `recovery=false`).
- `FRET_RUN_DISPLAY_SMOKE=1 cargo test -j 1 -p fret-host-winit --test hidden_window_smoke`:
  passed (`presents=2`, `release_polls=2`).
- `FRET_RUN_DISPLAY_SMOKE=timeout cargo test -j 1 -p fret-host-winit --test hidden_window_smoke`:
  passed (`presents=2`, one pending release poll, `window_retained=true`, `recovery=true`).
- `cargo nextest run -j 1 -p fret-host-winit --no-fail-fast`: 74/74 passed across 13 binaries.
- `cargo nextest run -j 1 -p fret-host-winit --test lifecycle_application --test lifecycle_frame
  --no-fail-fast`: 22/22 passed, including deferred metrics and non-recovery rebind cases.
- `cargo check -j 1 -p fret-host-winit --tests`: passed.
- `cargo clippy -j 1 -p fret-runtime -p fret-host-winit --all-targets -- -D warnings`: passed.
- `RUSTDOCFLAGS='-D warnings' cargo doc -j 1 -p fret-runtime -p fret-host-winit --no-deps`: passed.
- `cargo fmt --all -- --check` and `git diff --check`: passed.

## Explicit residuals

U13 remains open. This checkpoint proves the lifecycle/event-loop transaction with a real OS
Window and an injected backend, not a complete renderer or product host. It does not yet prove:

- real-wgpu surface/device recreation and backend-specific loss handling;
- automatic retry policy for a reversible bind rejection in the lifecycle composition (the
  render-driver boundary remains retryable and is covered separately);
- duplicate or stale release acknowledgements through a real renderer;
- the remaining native input/service producers, dispatcher acknowledgement, dynamic public
  Windows, or the public `fret::Spec` native journey;
- supervised native restart, web scheduling/full reload, or normal render-class removal of
  `FlatCompat`.

The preceding driver-only and failure-custody shards remain historical evidence at their recorded
baselines. This shard supersedes their statements that the display device-loss mode stops before
release or that lifecycle/event-loop rebind orchestration is still absent.
