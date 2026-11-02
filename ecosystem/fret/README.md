# `fret`

> [!WARNING]
> `fret` is undergoing a source-breaking architecture replacement. The current checkout is not a
> supported application-authoring release.

`fret` is the target application facade for Fret vNext. It will compose the default runtime, UI,
renderer, native/web host, and first-party Extensions without becoming a second owner for those
mechanisms.

## Current Status

The crate root exposes the accepted vNext control-plane vocabulary:

- `Entity`, `View`, `ViewCx`, `UpdateCx`
- `RenderOnce`, `ComponentCx`, `IntoElement`
- `Resource`, `Extension`, `ExtensionPoint`
- `Task`, `Subscription`

The package still contains frozen 0.1 modules and features while in-tree consumers migrate. Those
surfaces are not a compatibility promise and must not be used as a parallel authoring model.

There is intentionally no Cargo snippet, application skeleton, or generated-project quick start on
this branch. U22 must land one compile-checked native/web path together with the final facade,
scaffold, examples, and crate documentation. Until then, existing apps and cookbook examples are
internal migration and behavior probes.

## Target Boundary

The facade may:

- re-export the twelve ordinary authoring nouns from their owning crates;
- compose one default renderer and one selected target host;
- install focused default Extensions for settings, assets, themes, icons, fonts, i18n, and commands;
- expose curated recipe packages through explicit feature modules.

The facade must not:

- recreate runtime, state, element, handler, host, or rendering doctrine;
- expose a broad mutable application context during rendering;
- preserve the legacy render context, local state handles, application registries, plugin
  installers, driver assembly, or multiple child conversion paths as vNext compatibility APIs;
- make a target host depend on a concrete renderer implementation;
- add a second prelude or feature-gated vNext generation.

Advanced consumers depend directly on the narrow owner they implement, such as `fret-runtime`,
`fret-ui`, `fret-render`, `fret-render-wgpu`, `fret-host-winit`, or `fret-host-web`.

## Evidence

The facade-only compile fixture depends on `fret` with default features disabled:

```bash
python3 tools/test_vnext_facade_authoring.py
cargo check -p fret --no-default-features
```

Passing these checks proves the bounded authoring surface compiles. It does not prove startup, host
composition, packaging, or external adoption.

The existing desktop feature also provides `application::Spec::run`, composed from the same Spec
preparation as TestApp and the focused native lifecycle/renderer/executor owners. The independent
[native Spec fixture](../../tools/fixtures/vnext-native-spec-run/README.md) compiles one through
eight concrete initial roots and structured failure branches while depending only on `fret`.
Its compiler, CPU-owner, admitted OS/GPU and packaged results remain separate evidence. Complete
native defaults/services, supervised restart and the final desktop dependency cut remain open;
this fixture is not the supported starter reserved for U22.

Read the current contract state before relying on an API:

- [vNext authoring contract](../../docs/adr/0334-public-authoring-and-element-lowering-v2.md)
- [package and host contract](../../docs/adr/0338-vnext-crate-topology-and-host-boundaries.md)
- [implementation alignment](../../docs/adr/IMPLEMENTATION_ALIGNMENT.md)
- [crate boundary guide](../../docs/crate-usage-guide.md)
- [active refactor plan](../../docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md)

## License

Licensed under either Apache-2.0 or MIT.
