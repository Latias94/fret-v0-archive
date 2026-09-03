# U13 Native Failure-Custody Progress — 2026-09-03

Status: In progress

Authoritative unit:
`docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md` (`U13`)

Implementation baseline:
`13a13fe24d test(host): cover native failure custody`

Preceding progress evidence:
[`U13_PROGRESS_2026-09-02_DISPLAY_SMOKE.md`](U13_PROGRESS_2026-09-02_DISPLAY_SMOKE.md)

## Boundary proved by this checkpoint

The same process-main-thread hidden-Window harness now drives three explicit native-owner modes.
The backend remains injected so each failure is deterministic; the Window, native binding, and
renderer lease are real host-owned objects. This checkpoint proves failure custody, not real-wgpu
device recreation or successful target rebind.

- The normal mode still proves create → first present → exact OS resize → resized present → close →
  pending release → release acknowledgement → native destruction.
- The release-timeout mode configures a two-tick native release grace period and a backend that
  returns `Pending` repeatedly. After one observed pending poll, the render coordinator times out,
  quarantines the binding, and requests runtime recovery. The test verifies that the event-loop
  owner still retains one OS Window, the exact native binding, and the lifecycle Window; no
  `Released` transition or release acknowledgement is manufactured.
- The device-loss mode returns a backend error classified as `RebindRequired` on the second render,
  after the real OS resize has entered the renderer metrics path. The lifecycle requests recovery
  after one committed present, without beginning release, polling release, or dropping the Window
  or binding. The test deliberately does not call this a successful rebind.
- Teardown callbacks that arrive after the recovery exit are ignored by the smoke observer; they are
  platform cleanup rather than evidence that a failed release became `Released`.

## Observed gates

Toolchain/profile: `rustc 1.92.0 (ded5c06cf 2025-12-08)`, `cargo 1.92.0`,
`cargo-nextest 0.9.115`, `aarch64-apple-darwin`; default native features; real macOS display with
an injected backend; no diagnostics feature override.

- `FRET_RUN_DISPLAY_SMOKE=1 cargo test -j 1 -p fret-host-winit --test hidden_window_smoke`:
  passed (`resize=EventLoopCallback`, 1 metrics update, 2 presents, 2 release polls).
- `FRET_RUN_DISPLAY_SMOKE=timeout cargo test -j 1 -p fret-host-winit --test hidden_window_smoke`:
  passed after one pending backend release poll; the Window remained retained while recovery was
  requested.
- `FRET_RUN_DISPLAY_SMOKE=device-loss cargo test -j 1 -p fret-host-winit --test hidden_window_smoke`:
  passed (`renders=2`, `presents=1`, `begin_release=0`, `poll_release=0`, Window retained).
- `cargo nextest run -j 1 -p fret-host-winit --no-fail-fast`: 68/68 passed across 13 binaries.
- `cargo clippy -j 1 -p fret-host-winit --all-targets -- -D warnings`: passed.
- `RUSTDOCFLAGS='-D warnings' cargo doc -j 1 -p fret-host-winit --no-deps`: passed.
- `cargo fmt --all -- --check`, `git diff --check`, and `actionlint .github/workflows/ci.yml`:
  passed.

The three display modes are wired as sequential steps in the isolated `macos-latest` CI job and
as explicit workstream gates. Hosted-runner execution remains pending until CI runs this commit.

## Explicit residuals

U13 remains open. This checkpoint does not yet prove:

- real-wgpu composition consuming the same Window target;
- successful target rebind after `RebindRequired`, device-loss surface recreation, or a fresh
  binding generation;
- duplicate/stale release acknowledgements and release-timeout custody through the real wgpu owner;
- remaining native event/service producers, dispatcher acknowledgement, dynamic public Windows,
  supervised restart, or the public `fret::Spec` native journey.

The next U13 slice should implement and test a real-owner rebind/recreation transaction after exact
release acknowledgement, preserving logical target identity while advancing target and binding
generations. The failure-custody smoke should remain a narrow regression gate for the no-drop,
no-false-success boundary.
