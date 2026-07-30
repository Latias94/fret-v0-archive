# `fret-ui`

`fret-ui` owns Fret's backend-neutral UI mechanisms and the vNext element-authoring contracts.

## vNext surface

The intended ordinary surface is deliberately small:

- `RenderOnce`, `ComponentCx`, and `IntoElement` for stateless composition;
- `View` and `ViewCx` for Entity-owned stateful rendering;
- publication products consumed by Window-scoped layout, input, semantics, and paint stages.

`ComponentCx` is capability-limited. Persistent application state belongs to an `Entity<View>`;
scoped shared state belongs to `Resource`; callbacks lower to owner-bound handler identities.

## Boundary

This crate owns layout, hit testing, focus/input routing, text/IME mechanisms, semantics, element
lowering, and publication integration. It does not own component interaction policy or visual
recipes. Dismissal policy, focus traps, hover intent, and design-system defaults belong in
ecosystem policy and recipe crates.

The source tree still contains the frozen 0.1 retained tree, broad element context, and generic
cross-frame state machinery while vNext migration is active. Those modules are implementation
inputs, not supported authoring APIs. Do not widen or document them as a second public model.

## Evidence

```bash
cargo nextest run -p fret-ui
cargo clippy -p fret-ui --lib --features diagnostics -- -D warnings
python3 tools/check_vnext_ui_boundary.py
```

The normative contracts are [ADR 0334](../../docs/adr/0334-public-authoring-and-element-lowering-v2.md),
[ADR 0341](../../docs/adr/0341-capability-scoped-ui-handler-contexts.md), and
[ADR 0342](../../docs/adr/0342-frame-local-advanced-elements-and-sealed-node-dispatch.md).
