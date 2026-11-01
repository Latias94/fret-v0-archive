# Dependency Policy (Workspace-Level)

This document exists to keep early dependency decisions aligned with Fret’s long-term goals:
desktop-first now, wasm/WebGPU later, and a clean split between UI contracts and backend implementations.

ADRs 0334-0344 define the accepted vNext target. The complete target topology is not implemented;
current crate paths below are migration evidence where explicitly labeled.

## Principles

- Prefer workspace-managed dependencies (`[workspace.dependencies]`) to keep versions consistent.
- Keep portable kernel crates free of target, renderer, live-code, diagnostics-runtime, and
  ecosystem policy dependencies:
  - no `winit`, `wgpu`, `web-sys`, platform SDK, Subsecond, or policy/recipe crates,
  - no layout engine in `fret-core`.
- `fret-render` is backend-neutral and may depend on `raw-window-handle`, but not on `wgpu`,
  `winit`, `web-sys`, or a target host.
- Only `fret-render-wgpu` owns the default wgpu dependency and GPU surface/presentation types. It
  does not depend on a target host or name winit/web-sys target types.
- Native/web hosts depend on the backend-neutral render contract and never on wgpu, Subsecond,
  diagnostics policy, or component recipes.
- Only `fret-live-subsecond` depends on Subsecond; `fret-runtime` owns patch policy and accepts an
  injected engine contract.
- Keep platform/render dependencies out of headless, primitive, and recipe crates unless an
  explicitly advanced interop contract requires one.
- Avoid forcing a global async runtime:
  - concrete renderer composition may use a bounded bootstrap executor for wgpu init,
  - owner-bound Tasks/Subscriptions return origin-tagged data through runtime ingress.

## vNext Dependency Direction

```text
core <- platform
core/platform <- runtime
core/runtime/render <- ui
render <- render-wgpu
platform/runtime/ui/render <- host-winit | host-web
runtime <- live-subsecond
core <- ui-headless
core/ui-headless/ui <- ui-primitives
ui/ui-primitives <- recipes (policy points upward only)
runtime/ui/render-wgpu/host/recipes <- fret composition
```

Arrows mean "may depend on" from right to left. Composition selects exactly one target host and a
renderer; hosts do not select renderers. Optional diagnostics observes portable/runtime/UI
contracts without becoming a kernel dependency.

All retained public Fret crates in a vNext release wave use the exact `=<wave version>` requirement
for Fret-to-Fret dependencies. A supported graph cannot mix 0.1/0.2, wave IDs, or Fret package
versions.

## Pinning Policy

- Pin toolchain when required by upstream crates (e.g. wgpu MSRV). See `rust-toolchain.toml`.
- Pin fast-moving foundational crates in `[workspace.dependencies]`:
  - `wgpu`
  - `winit`
- When reading upstream references, prefer pinned `repo-ref/*` checkouts. See `docs/repo-ref.md`.

The bounded [Parley glyph-count correction](workstreams/fret-vnext-architecture-refactor-v1/U28_PROGRESS_2026-11-02_PARLEY_CLUSTER_COUNT.md)
uses the existing workspace dependency with an exact local version and a direct path into excluded
`vendor/parley`. Its provenance and small patch retain upstream licenses/features/dependencies.
Source/path consumers receive the repair; registry-only package admission remains open until a
reviewed shipping dependency or explicit distribution decision supplies it. This does not authorize
unrelated vendoring or a general dependency fork policy.

## Error/Logging Dependencies

- `thiserror`: typed errors in library crates.
- `tracing` (+ optional `tracing-subscriber` in binaries/demos): structured logs/spans.

## Persistence / File Formats

- `serde`: shared derive for versioned on-disk formats (layout/keymap/settings).
- `serde_json`: JSON I/O at app/demo boundaries (aligns with ADR 0014).

## Current 0.1 Platform Capability Implementation

- Clipboard access is implemented at the platform backend boundary (not in UI/core):
  - `fret-platform` defines the portable clipboard contract,
  - `fret-platform-native` uses `arboard` to implement desktop clipboard I/O,
  - apps/runners drain clipboard effects via `Effect`s (see ADR 0041).

The vNext owner is the selected target host behind `fret-platform` ports; the old
`fret-platform-native`/runner effect path remains implementation evidence until its migration unit.

## Drift Checks

- Validate crate layering and forbid backend leakage: `python3 tools/check_layering.py`
- Validate source-level responsibility drift: `python3 tools/check_surface_policy.py --compare-ref <immutable-baseline-commit>`
- Validate ADR ID uniqueness: `python3 tools/check_adr_numbers.py`
- Validate vNext ADR owner/supersession edges: `python3 tools/check_adr_supersession.py`
- Validate minimal consumption profiles: `python3 tools/check_consumption_profiles.py`
