# Repository Structure (Core vs Ecosystem)

This document distinguishes the accepted vNext target from the current 0.1 physical inventory.

Primary goal:

- Make it obvious what is **core framework** vs what is **ecosystem / likely-to-move**.
- Keep the core workspace approachable (Bevy-like "few top-level buckets", minimal hierarchy).
- Preserve portable-kernel, policy, target, and runnable-harness ownership even when package names
  change. ADR 0338, not superseded ADRs 0037/0092, owns the target package graph.

## vNext Target Roles

| Role | Target owner |
| --- | --- |
| Stable code-free values | `fret-core` |
| Portable target/service ports | `fret-platform` |
| Concrete app/runtime ownership | `fret-runtime` |
| View/element lowering, retained UI mechanisms, and direct `Application` integration | `fret-ui` |
| Backend-neutral rendering and target leases | `fret-render` |
| Concrete default GPU renderer | `fret-render-wgpu` |
| Native target host | `fret-host-winit` |
| Web target, DOM/ARIA, and reload host | `fret-host-web` |
| Optional patch-engine adapter | `fret-live-subsecond` |
| Pure interaction state | `fret-ui-headless` |
| Design-system-neutral interaction/composition | `fret-ui-primitives` |
| Optional diagnostics implementation | `fret-diag-runtime` |
| Ordinary composition root | `fret` |
| Public scaffold, diagnostics, patch producer, supervisor | `fretboard` |

The former integrated UI bridge package has already been deleted; `fret-ui` now integrates directly
with `fret_runtime::Application`. `fret-app`, `fret-render-core`, `fret-platform-native`,
`fret-platform-web`, `fret-runner-winit`, `fret-runner-web`, `fret-launch`, `fret-framework`,
`fret-bootstrap`, and `fret-ui-kit` remain migration-era packages scheduled for deletion after their
owners and consumers move. No 0.2 compatibility wrapper is planned.

## Top-Level Buckets

Recommended top-level layout:

- `crates/`: **Core framework** crates (stable boundaries; framework + backends + runner glue).
- `ecosystem/`: **Ecosystem crates** incubated in-tree (components, icon sets, app kits). These are expected to evolve quickly and may move to another repository in the future.
- `apps/`: Runnable apps / end-to-end harness shells (not in `default-members`).
- `docs/`: Architecture docs + ADRs (source of truth).
- `tools/`: Scripts and maintenance utilities (e.g. layering checks).
- `repo-ref/`: Pinned upstream references (not build dependencies).
- `assets/`, `themes/`, `goldens/`, `screenshots/`: Non-code assets and test fixtures.

Notes:

- `target/` is generated and should remain out of VCS.
- `themes/` holds shared theme and preset JSON assets that are loaded by demos and ecosystem crates.
- `goldens/` holds golden/reference data for web parity, headless conformance, and fixture-driven tests.
- `local/` is an ignored workspace scratch area for generated sample apps and scaffold compile checks.
- `.tmp/` is disposable local scratch space and should not carry source-of-truth artifacts.
- `.fret/` is local state + debug artifacts by default, but project-scoped config files like
  `.fret/settings.json` / `.fret/keymap.json` / `.fret/menubar.json` / `.fret/layout.json` may be checked into VCS (ADR 0014).
- Target crate boundaries are locked by ADR 0338. ADR 0092 describes the historical 0.1 topology.

## Current 0.1 `crates/` Inventory

The current checkout contains:

- Contracts / portable core:
  - `fret-core`
  - `fret-runtime`
- Default integrated runtime:
  - `fret-app`
  - `fret-ui` (integrates directly with `fret_runtime::Application`)
- Backends (desktop-first now, wasm/WebGPU later):
  - `fret-platform` (portable contracts)
  - `fret-platform-native` (desktop backend)
  - `fret-platform-web` (web backend)
  - `fret-runner-winit` (winit platform adapter: event mapping + input normalization)
  - `fret-runner-web` (compat shim re-exporting `fret-platform-web`)
  - `fret-render` (wgpu-based renderer)
- Integration / wiring:
  - `fret-launch` (cross-platform launcher glue: desktop-first native runner + wasm/WebGPU runner)
- Manual assembly facade:
  - `fret-framework` (advanced/manual framework re-exports)
- Other core glue:
  - `fret-a11y-accesskit`
  - `fret-fonts` (bundled default fonts for wasm/bootstrap)

Current-inventory rule of thumb:

- If a crate is required to explain the core architecture in `docs/architecture.md`, it belongs in `crates/`.

## Current 0.1 `ecosystem/` Inventory

`ecosystem/` is for crates that are useful and real, but not part of the minimal framework kernel.

Common examples:

- Component/policy layers built on top of `fret-ui`:
  - `fret-ui-kit`
  - `fret-docking` (was `fret-ui-docking`)
  - `fret-ui-shadcn`
- "App kit" / default app policies:
  - `fret` (desktop-first batteries-included app facade)
  - `fret-bootstrap` (opinionated startup glue over `fret-launch`)
  - `fret-ui-assets` (UI render asset caches and upload helpers)
- Icons:
  - `fret-icons` (primitives/registry)
  - `fret-icons-lucide` (icon set)
  - `fret-icons-radix` (icon set)
- Node/flow graph incubation:
  - `jellyflow-core` (headless graph primitives and transaction ops/history split out from `fret-node`)
  - `jellyflow-runtime` (headless store, rules, schema/profile pipeline, callbacks, and runtime projections)
  - `fret-node` (Fret adapter and compatibility facade over Jellyflow-backed node graph surfaces; UI surfaces and kit recipes remain here)

Deferred extraction option:

- `ecosystem/` can be extracted to a separate `fret-components` repository with minimal churn.

## vNext Naming Guidelines (User Cognition)

Prefer names that encode **layer** and avoid ambiguous "sounds-like-core" labels.

- Use `fret-ui-headless` for pure state machines, `fret-ui-primitives` for neutral interaction and
  composition policy, and `fret-ui-*` recipe names for design-system surfaces.
- Use `fret-docking` for the canonical docking UI + interaction policy layer (core model/ops live in `fret-core`).
- Use `fret-icons-*` for icons and icon sets.
- Keep target hosts explicit (`fret-host-*`) and separate from concrete renderers (`fret-render-*`).

## Cargo Workspace Membership

The workspace should include both buckets:

- `crates/*`
- `ecosystem/*`
- `apps/*`

This keeps demos and layering checks consistent while still communicating "core vs ecosystem" through the folder name.

## `apps/` (Runnable Harnesses)

`apps/` is for runnable apps and end-to-end harnesses that exercise the full stack.

Current apps:

- `fret-examples`: shared harness code (components gallery, docking demos, smoke tests).
- `fret-demo`: native harness shells (thin wrappers over `fret-examples`).
- `fret-demo-web`: wasm harness shell (Trunk + `#[wasm_bindgen(start)]`, thin wrapper over `fret-examples`).
- `fretboard`: dev CLI for running native/web demos with consistent flags.

## Extraction Policy (When to Move `ecosystem/` Out)

Indicators that a crate (or the whole `ecosystem/`) should move to a separate repository:

- Faster iteration cadence than core framework contracts.
- Frequent API churn that would be noisy in the main `fret` repo tags/releases.
- Desire to publish/ship optional components independently from core backends.

When extracting after vNext registry validation:

- Preserve only vNext crate names and public API paths; superseded 0.1 paths are not compatibility
  constraints.
- Keep the `fret` app facade thin and framework/app-kit oriented; do not turn it into a component
  catalog that should live in ecosystem recipe crates.
