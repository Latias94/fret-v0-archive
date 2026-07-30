# Repository Structure

This page defines the meaning of repository directories. It does not maintain a package inventory.
The machine-readable package state lives in
[`tools/vnext/package_disposition.toml`](../tools/vnext/package_disposition.toml), and ADR
[0338](./adr/0338-vnext-crate-topology-and-host-boundaries.md) owns the target dependency graph.

## Top-Level Layout

| Path | Purpose | Stability |
| --- | --- | --- |
| `crates/` | Portable values, runtime and UI mechanisms, rendering, target hosts, accessibility, fonts, and localization | Framework-owned boundaries |
| `ecosystem/` | Facade composition, headless state, primitives, recipes, docking, assets, icons, and domain integrations | Incubating; may move out of tree |
| `apps/` | Runnable behavior, diagnostics, performance, and migration harnesses | Internal evidence, not public API |
| `docs/adr/` | Accepted and superseded architectural decisions | Normative for active contracts |
| `docs/plans/` | Current cross-unit sequencing | Execution-only |
| `docs/workstreams/` | Mutable current lanes and self-contained historical closeouts | Execution memory |
| `docs/knowledge/engineering/` | Immutable engineering-memory shards and derived rollups | Historical evidence |
| `tools/` | Repository gates, generators, diagnostics, and release tooling | Internal unless exposed by `fretboard` |
| `repo-ref/` | Pinned upstream source references | Never a build dependency |
| `assets/`, `themes/`, `goldens/`, `screenshots/` | Shipped assets and test evidence | Owned by their consuming package or gate |

Generated and local state stays outside source authority:

- `target/` is Cargo output.
- `local/` and `.tmp/` are disposable scratch space.
- `.fret/` is local runtime state by default. Explicit project configuration may be tracked under
  the versioning contract in ADR 0014.

## Target Owners

The target package roles are:

| Responsibility | Owner |
| --- | --- |
| Code-free identities and portable values | `fret-core` |
| Portable platform services | `fret-platform` |
| Application, Entity, Resource, Extension, owner, epoch, handler, and work lifecycle | `fret-runtime` |
| View/Element lowering and retained UI mechanisms | `fret-ui` |
| Backend-neutral frame and target contracts | `fret-render` |
| Concrete GPU implementation | `fret-render-wgpu` |
| Native target host | `fret-host-winit` |
| Browser target and DOM accessibility host | `fret-host-web` |
| Optional injected patch adapter | `fret-live-subsecond` |
| Pure interaction state | `fret-ui-headless` |
| Design-system-neutral composition policy | `fret-ui-primitives` |
| Ordinary application composition | `fret` |
| Scaffold, diagnostics, manifest production, and restart supervision | `fretboard` |

The physical presence of a package does not make it a target owner. Migration-era packages remain
only while their consumers and characterized behavior move. Do not add new consumers or public
features to a package marked `merge`, `split`, `delete`, or `frozen` in the disposition ledger.

## Placement Rules

1. Put hard portable/runtime/UI/render/host mechanisms in `crates/` under the owner selected by ADR
   0338.
2. Put interaction policy, recipes, assets, icons, and domain integrations in `ecosystem/`.
3. Put executable validation in `apps/`; do not use an app package to define a framework contract.
4. Keep package-specific tests and fixtures beside their owner. Keep cross-package topology and
   release gates in `tools/`.
5. Keep stable decisions in ADRs, current sequencing in the active plan, and command output in the
   active workstream or immutable Wiki memory.
6. Do not create a compatibility crate or aggregate facade to avoid choosing the semantic owner.

## Workspace Policy

The Cargo workspace includes `crates/*`, `ecosystem/*`, and `apps/*` so dependency and compile
profiles can be checked together. Apps remain outside `default-members` where appropriate.

An ecosystem package may move to another repository after vNext registry validation when it has an
independent release cadence or policy surface. Extraction preserves only vNext names and contracts;
the 0.1 package graph is not a compatibility requirement.

Validate the physical graph with:

```bash
python3 tools/check_vnext_topology.py
python3 tools/check_layering.py
```

Use the [crate boundary guide](./crate-usage-guide.md) for consumer choices and
[implementation alignment](./adr/IMPLEMENTATION_ALIGNMENT.md) for what is usable today.
