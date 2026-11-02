# Crate and Package Boundary Guide

This page describes the accepted vNext package ownership model. It is not an application tutorial.
The current checkout still contains frozen 0.1 packages while their consumers migrate, so package
existence alone does not make a package a supported dependency.

The machine-readable disposition ledger is
[`tools/vnext/package_disposition.toml`](../tools/vnext/package_disposition.toml). ADR 0338 owns the
target topology; the implementation alignment page records what is usable today.

## User Profiles

| Consumer | Target dependency | Boundary |
| --- | --- | --- |
| Ordinary application | `fret` | Future sole taught facade for default Extensions, host selection, and the twelve-name control plane. This path is not consumable until U22. |
| Reusable component recipe | `fret-ui-shadcn` or another recipe crate | Visual and product policy. Do not depend on a legacy aggregate merely for convenience. |
| Design-system-neutral interaction | `fret-ui-primitives` | Overlay, focus-scope, dialog, menu, select, and popover composition. |
| Headless state machine | `fret-ui-headless` | Portable interaction state without rendering policy. |
| Editor workspace integration | `fret-docking` plus owning crates | Dock graph, persistence, tear-out, and code-free Extension contributions. |
| Advanced framework integration | Direct owning crates | Depend on the narrow runtime, UI, render, or host contract you implement. There is no replacement aggregate facade. |

There is intentionally no copyable dependency snippet while the facade and hosts are incomplete.
U22 must introduce the native and web onboarding paths together with compile-checked external
fixtures.

The current controlled single-line field uses `fret::authoring::text_input(value)` with an enclosing
View's `on_edit` listener. `TextEdit` supplies previous committed bytes and the proposed String;
the View checks and accepts that value. `fret-ui-primitives` owns neutral composition, while the
advanced `fret-ui::authoring` constructor accepts controlled `TextInputProps` only. Legacy Model
props do not enter this receiving path. Portable input and required-hardware offscreen validation
are recorded in the [receiver receipt](workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-11-01_CONTROLLED_TEXT_RECEIVER.md);
native OS text-client/IME, complete facade/onboarding and release-cost acceptance remain separate.

The focused `fret::commands` module obtains existing command metadata and keymap values from
`fret-runtime`. Configure explicit bindings through the App `KEYMAP` Resource on the application
specification; it does not expose the old raw-Application default-keybinding installer. The
[bounded owner correction](workstreams/fret-vnext-architecture-refactor-v1/U15A_PROGRESS_2026-11-02_COMMAND_OWNER.md)
does not complete the remaining facade/package cut or introduce a supported starter.
The [minimal dependency follow-up](workstreams/fret-vnext-architecture-refactor-v1/U15A_PROGRESS_2026-11-02_APP_DEPENDENCY.md)
now excludes the migration application package from the standalone defaults-off consumer graph;
default desktop and workspace retain their separate migration policies.

## Stable Vocabulary

Ordinary authoring is limited to:

- `Entity`, `View`, `ViewCx`, `UpdateCx`
- `RenderOnce`, `ComponentCx`, `IntoElement`
- `Resource`, `Extension`, `ExtensionPoint`
- `Task`, `Subscription`

Names outside this set may be domain values, element/style values, or explicit advanced contracts.
They must not become a second application control plane.

## Target Owners

| Package | Owns | Must not own |
| --- | --- | --- |
| `fret-core` | Code-free identities, geometry, and wire-safe values | Runtime code, UI policy, GPU, or platform handles |
| `fret-platform` | Portable platform service contracts | winit, DOM, or concrete host assembly |
| `fret-runtime` | Application lifecycle, Entity identity, Resources, Extensions, handlers, Tasks, Subscriptions, commands, owners, epochs, and Window publication identity/head/validation/retirement | Element rendering, GPU implementation, or broad mutable host traits |
| `fret-ui` | View and Element authoring, Window UI products and publication transaction orchestration, layout/input/focus/text/semantics mechanisms | Publication identity/head ownership, component-recipe policy, concrete renderer, or target event loop |
| `fret-render` | Backend-neutral scene, renderer, target-lease, and acknowledgement contracts | wgpu, winit, web APIs, or application policy |
| `fret-render-wgpu` | Concrete GPU device, surface, resource, upload, and presentation implementation | OS Window, browser Canvas, or runtime ownership |
| `fret-host-winit` | Native event loop, Window lifetime, platform services, frame coordination, and renderer injection | Subsecond implementation or renderer internals |
| `fret-host-web` | Browser scheduling, Canvas lifetime, DOM accessibility, web services, and full-reload signalling | Native APIs or concrete GPU policy |
| `fret-live-subsecond` | Optional Subsecond adapter behind the runtime patch protocol | Safe-point policy, host ownership, or baseline restart guarantees |
| `fret` | Small public facade, default Extensions, and target composition | Duplicate runtime/UI doctrine or manual driver assembly |
| `fretboard` | Build manifests, project utilities, diagnostics workflows, and restart supervision; U22 owns a new vNext scaffold | Framework runtime behavior |

`fret-host-winit`, `fret-host-web`, `fret-live-subsecond`, and the final `fret` composition are target
owners, not evidence that the current implementations are complete.

## Packages Being Removed

| Current package | Final disposition | Replacement owner |
| --- | --- | --- |
| `fret-app` | Merge, then delete | `fret-runtime` |
| `fret-framework` | Delete | Direct owning crates or `fret` |
| `fret-bootstrap` | Split, then delete | `fret`, focused default Extensions, diagnostics, and live-code owners |
| `fret-launch` | Split, then delete | `fret-host-winit`, `fret-host-web`, `fret-live-subsecond`, and `fret` |
| `fret-ui-kit` | Split, then delete | `fret-ui`, `fret-ui-headless`, `fret-ui-primitives`, and recipe crates |
| `fret-platform-native` and `fret-runner-winit` | Converge | `fret-host-winit` |
| `fret-platform-web` and `fret-runner-web` | Converge | `fret-host-web` |
| `fret-render-core` | Merge, then delete | `fret-render` |

Do not add new consumers, features, or public teaching material to these packages. Existing uses are
migration inventory and behavior evidence only.

## Deferred Ecosystem

Plot, chart, Material, AI, node graph, editor, router, and similar domain packages are outside the
architecture-critical path. They must eventually consume vNext owners, but their product redesign
is deferred. A deferred package does not define a new framework-wide state, extension, host, or
element model.

## Dependency Rules

1. Depend on the semantic owner, not the package with the most re-exports.
2. Keep portable crates free of winit, web APIs, wgpu, and target-specific handles.
3. Keep renderer contracts backend-neutral and concrete GPU state in `fret-render-wgpu`.
4. Keep interaction and visual policy out of `fret-ui`.
5. Keep application state in Entity-owned views or scoped Resources, never Window-retained typed
   `Any` stores.
6. Add global behavior through transactional Extensions and attributable ExtensionPoints.
7. Treat temporary dependency allowances as deletion queues, not supported architecture.

Validate topology with:

```bash
python3 tools/check_vnext_topology.py
python3 tools/check_layering.py
```

See [ADR 0338](./adr/0338-vnext-crate-topology-and-host-boundaries.md),
[implementation alignment](./adr/IMPLEMENTATION_ALIGNMENT.md), and the
[repository structure](./repo-structure.md) for the corresponding contracts and physical layout.
