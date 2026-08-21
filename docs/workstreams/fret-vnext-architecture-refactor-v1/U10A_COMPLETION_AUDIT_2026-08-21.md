# U10a Completion Audit — 2026-08-21

Status: Complete

Authoritative unit:
`docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md` (`U10a`)

Implementation baseline: `be7d5214ca`

## Decision

U10a is complete for the mandatory, mode-neutral recovery boundary. One runtime-owned
coordinator now records a code-free request, closes ordinary admission, waits for one exact
live-code safe point, captures the R34 checkpoint, drives the existing consuming final-exit
protocol, and emits a typed native-restart or web-reload handoff. The coordinator has no patch,
artifact, reconstruction, engine, or Subsecond authority.

The completion boundary is deliberately narrower than U13/U19 and U10b. Paint and Present are
represented by the same runtime activity/safe-point contract and have fault-injection coverage;
real renderer acknowledgement, host scheduling, surface lifetime, and first-frame delivery remain
owned by U12, U13, U19, and U11a. Conditional all-Window reconstruction remains U10b work.

## Scenario closure

| Scenario | Current implementation and proof | Result |
| --- | --- | --- |
| 1. Safe point and one-way admission | `RecoveryCoordinator` records one runtime/session-bound request and coalesces repeats. Dispatch, inbox drain, Render, Paint, and Present activity guards participate in the same observation. The safe point reports named active-execution, frame-local, transaction, candidate, and owner-reap blockers; once claimed, ordinary admission cannot reopen. | Complete |
| 2. Sticky first fault with usable shutdown authority | `ApplicationRecovery` captures a code-free checkpoint before consuming `ApplicationLifecycleFinalExit`. Final exit continues Window, target, carrier, owner, Extension, authority, port, and Application cleanup after the first fault. `RecoveryShutdownReport` preserves the original request reason and separately reports the first secondary teardown failure plus blocked Window scopes/runtime blockers. Panic, checkpoint-contention, retained-Window, and Application-drop regressions cover the boundary. | Complete |
| 3. Repeated requests and host-specific outcomes | `RecoverySessionId`, `RecoveryRequestSnapshot`, and the runtime's first-reason cell make concurrent/repeated requests deterministic. The same checkpoint/report contract feeds `NativeRecoveryHandoff::SupervisedRestart` or `WebRecoveryHandoff::FullReload`; mode mismatch is returned to the owning adapter rather than silently converted. | Complete |
| 4. Bounded timeout without rollback or reopening | Safe-point timeout produces `RetainedAtProcessBoundary` with `SafePointUnavailable` and named activity blockers. The final-exit gate remains permanent; no timeout branch returns to ordinary dispatch or claims value rollback. | Complete |
| 5. No U25/live-code dependency | Recovery types contain only code-free reasons, runtime/session/target IDs, Resource snapshots, Window attachment descriptors, blockers, and teardown phases. Runtime, native, web, and ordinary facade profiles contain no `PreparedPatch`, `PatchEngine`, Subsecond, manifest, or raw engine payload dependency. | Complete |

## Observed gates

- Focused recovery/final-exit nextest: 85/85 passed.
- Full `fret-runtime` nextest: 1,076/1,076 passed.
- Full `fret-host-winit` nextest: 5/5 passed.
- `cargo clippy -j 1 -p fret-runtime -p fret-host-winit --all-targets -- -D warnings`: passed.
- `cargo check -j 1 -p fret-host-web --target wasm32-unknown-unknown`: passed.
- `cargo clippy -j 1 -p fret-host-web --target wasm32-unknown-unknown -- -D warnings`: passed.
- `cargo fmt --all` and `git diff --check`: passed.
- Layering, vNext topology, workstream-state, ADR supersession, and strict skill-contract gates:
  passed.

## Explicit residual boundaries

- U12 still owns the backend-neutral renderer, surface-target lease, presentation, and release
  acknowledgement contract. U10a's Paint/Present lanes are runtime accounting seams, not a claim
  that a real GPU frame has been presented.
- U13/U19 still own real native and browser host scheduling, input/service ports, and first-frame /
  full-reload journeys. The new host modules only translate the shared typed handoff.
- U11a owns the supervised native build/watch/process loop. U10a does not spawn or supervise a
  replacement process.
- U10b owns conditional all-Window reconstruction and any in-process code-epoch transition.
- Actual pointer-bearing diagnostics telemetry remains an explicit U15a/U9b product boundary; the
  diagnostics feature itself no longer changes ordinary retained-product semantics.
- The owner-crate raw `ExtensionTransaction` polling seam still contains panic-on-misuse behavior.
  That is a separate API-surface hardening item and is not required to prove U10a's recovery
  coordinator or host handoff contract.
