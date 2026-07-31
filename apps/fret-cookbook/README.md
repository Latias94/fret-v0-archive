# `fret-cookbook`

> [!WARNING]
> This package is a frozen 0.1 migration and behavior harness. It is not a vNext tutorial or a
> supported application-authoring surface.

The examples remain in-tree only where they exercise behavior that must survive the vNext
replacement. Do not copy their state, context, startup, handler, or child-conversion patterns into
new code. U22 owns either migrating an example to the sole vNext authoring model or deleting it.

Maintainers can discover the current runnable probes without a hand-maintained catalog:

```bash
cargo run -p fretboard-dev -- list cookbook-examples --all
```

Use focused `cargo nextest` suites or diagnostic scripts when a probe is named by an active ADR or
workstream. Public onboarding will return only after the packaged external-workbench gate proves a
native and web path.

- [vNext authoring contract](../../docs/adr/0334-public-authoring-and-element-lowering-v2.md)
- [external workbench plan](../../docs/plans/2026-07-12-001-refactor-external-workbench-validation-plan.md)
- [active architecture plan](../../docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md)
