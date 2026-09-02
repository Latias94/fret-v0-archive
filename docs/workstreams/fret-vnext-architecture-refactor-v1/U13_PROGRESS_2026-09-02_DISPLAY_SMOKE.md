# U13 Display-backed Native Host Progress — 2026-09-02

Status: In progress

Authoritative unit:
`docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md` (`U13`)

Implementation baseline:
`4e123f4dde feat(host): prove display-backed native lifecycle`

Preceding progress evidence:
[`U13_PROGRESS_2026-09-02.md`](U13_PROGRESS_2026-09-02.md)

## Boundary proved by this checkpoint

This checkpoint closes the injected-renderer display-backed create → first present → physical
resize → resized present → close → release acknowledgement → native destruction journey. It does
not claim real-wgpu composition, target rebind, device-loss recovery, or release-timeout custody.

- `NativeLifecycleInitialWindow` now owns its one-shot native `WindowAttributes` separately from
  the typed root and lifecycle request. The attributes are consumed exactly once by the real
  event-loop owner; this hidden host-composition seam is not presented as the future public
  `WindowOptions` contract.
- `NativeEventLoopOwner::request_window_surface_size` names the exact current
  `NativeWindowBinding` and never lends the retained Window. Stale bindings, missing owner state,
  non-open Windows, and missing Window storage reject before winit. A synchronous platform result
  is distinguished from an asynchronous callback so either outcome can enter the same exact
  `SurfaceResized` admission path.
- The custom-harness smoke runs winit on the process main thread and creates an invisible real OS
  Window. Its injected backend borrows and validates both real window and display handles during
  asynchronous bootstrap and surface binding, but stores neither handle. Bootstrap, bind, metrics,
  render, present, and release all assert the event-loop thread identity.
- The local macOS run observed an actual `WindowEvent::SurfaceResized` callback for the requested
  `480 × 320` physical size. That callback produced one renderer metrics update, then the next
  redraw produced the second committed present. The test rejects a clamped/foreign size rather
  than accepting any resize-shaped event.
- Close forces the injected backend's first release poll to remain pending. The test observes that
  the native Window is still retained at that point, accepts destruction only after the second
  poll returns ready, verifies the application binding is removed, and proves the old binding is
  then rejected as stale. A resize attempted while Closing is also rejected without another
  renderer metrics call.
- The harness has a 15-second event-loop deadline. Ordinary workspace/nextest runs do not require
  a display and report the custom binary as skipped; the explicit gate sets
  `FRET_RUN_DISPLAY_SMOKE=1`, so missing display access or any absent lifecycle transition is a hard
  failure. `.github/workflows/ci.yml` now wires that command into an isolated `macos-latest` job.
  The workflow passes local `actionlint`; hosted-runner execution remains pending until CI runs the
  implementation commit.

## Observed gates

Toolchain/profile: `rustc 1.92.0 (ded5c06cf 2025-12-08)`, `cargo 1.92.0`,
`cargo-nextest 0.9.115`, `aarch64-apple-darwin`; default features for `fret-runtime`, `fret-render`,
and `fret-host-winit`; real macOS display with an injected backend; no diagnostics feature
override.

- `FRET_RUN_DISPLAY_SMOKE=1 cargo test -j 1 -p fret-host-winit --test hidden_window_smoke`:
  passed with `resize=EventLoopCallback`, 1 metrics update, 2 presents, and 2 release polls.
- `cargo test -j 1 -p fret-host-winit --test hidden_window_smoke` without the hard gate: exited
  successfully after explicitly reporting that the display smoke was skipped.
- `cargo check -j 1 -p fret-host-winit --tests`: passed.
- `cargo nextest run -j 1 -p fret-host-winit --test lifecycle_application --no-fail-fast`:
  11/11 passed.
- `cargo nextest run -j 1 -p fret-runtime -p fret-render -p fret-host-winit --no-fail-fast`:
  1,176/1,176 passed across 39 binaries.
- `cargo clippy -j 1 -p fret-runtime -p fret-render -p fret-host-winit --all-targets -- -D warnings`:
  passed; the focused host-only rerun after final smoke tightening also passed.
- `RUSTDOCFLAGS='-D warnings' cargo doc -j 1 -p fret-runtime -p fret-render -p fret-host-winit
  --no-deps`: passed.
- `cargo check -j 1 --workspace`: passed.
- `cargo fmt --all -- --check`, `git diff --check`, and `actionlint .github/workflows/ci.yml`:
  passed.
- `python3 tools/check_layering.py`: passed for 104 package roles.
- `python3 tools/check_vnext_topology.py`: passed for 105 packages and 22 app-only profiles.
- `python3 tools/audit_crate.py --crate fret-host-winit`: passed; the initial-Window value object is
  isolated in a 67-line module and `lifecycle_application.rs` remains at 667 lines.
- `python3 tools/report_largest_files.py --top 30 --min-lines 800`: no new source file enters the
  largest-file report; the existing event-loop owner grows only with its exact Window operation.
- `python3 tools/check_workstream_state.py`: passed for 5 workstream manifests including this
  evidence shard.
- `python3 tools/check_adr_supersession.py`: passed.
- `python3 tools/check_u9_retained_state_debt.py`: passed at the frozen 9/9 occurrence budget.
- `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols`: passed
  for 19 repository skills.

## Explicit residuals

U13 remains open. This checkpoint does not yet prove:

- hosted macOS CI execution of the newly wired real-display job;
- real-wgpu composition consuming the same Window target and presentation contract;
- target rebind, device-loss surface recreation, stale/duplicate release acknowledgement, or
  release-timeout target retention under the real event-loop owner;
- pointer, keyboard, IME, focus, move, clipboard, file, timer, URL, effect, and accessibility event
  translation/service producers;
- dynamic multi-Window requests, stable public Window keys/options, session restore, or the public
  `fret::Spec` native journey (U15b);
- dispatcher/join ownership and cooperative/non-cooperative Task/Subscription shutdown;
- normal render-class operation without `FlatCompat` (U18);
- supervised native restart (U11a) or browser scheduling/full reload (U19).

The next U13 slice should close real-owner rebind/device-loss and release-timeout custody against
the same exact binding/target generations. The injected display smoke should remain narrow: it is
the permanent real-Window lifetime gate, not a second host implementation or a place to simulate
every renderer failure.
