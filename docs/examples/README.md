# Example Status

The applications and cookbook examples in this checkout are migration and behavior probes. They
exercise existing layout, input, focus, text, accessibility, rendering, docking, diagnostics, and
component behavior while the public authoring model is replaced.

They are not a supported onboarding surface and should not be copied into new applications. In
particular, examples that use the 0.1 app prelude, local state, model, installer, host, or launch
APIs describe owners scheduled for deletion.

## Probe Classes

| Class | Location | Purpose |
| --- | --- | --- |
| Focused behavior | `apps/fret-cookbook/examples/` | Small reproducible mechanism and component probes |
| Integrated behavior | `apps/fret-examples/` | Cross-subsystem application workflows |
| Component evidence | `apps/fret-ui-gallery/` | Recipe, accessibility, layout, and diagnostics coverage |
| Host shells | `apps/fret-demo*` | Native and web composition evidence |
| Tooling | `apps/fretboard*` | Scaffolding, diagnostics, and maintainer workflows |

Use the owning test or diagnostics command named by the active workstream when validating a probe.
Do not infer public API stability from an application compiling in this workspace.

## Public Onboarding

U22 of the
[vNext architecture plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md)
creates the next public examples from compile-checked downstream fixtures. Until that unit closes,
the repository intentionally has no first-hour or golden-path application tutorial.

The accepted vocabulary and implementation state are documented in the
[documentation index](../README.md) and
[implementation alignment](../adr/IMPLEMENTATION_ALIGNMENT.md).
