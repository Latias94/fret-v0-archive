# IMUI Plot Adapter Proof v1 - Closeout Audit

Status: closed
Closed: 2026-05-25
Last updated: 2026-07-30

## Final Outcome

This lane shipped `fret-plot/imui` as an opt-in `UiWriter` adapter over the existing declarative
plot panels. The adapter delegates to `fret_plot::declarative`; it does not restore the deleted
retained plot bridge or create a second plot implementation.

Plot ownership remains in `fret-plot`. Neither `fret-imui` nor `fret-ui-kit::imui` should acquire a
dependency on `fret-plot`, and root-facade plot sugar remains unjustified without repeated product
pressure.

## Durable Evidence

- Optional feature and dependency declaration: `ecosystem/fret-plot/Cargo.toml`
- Feature-gated module and boundary test: `ecosystem/fret-plot/src/lib.rs`
- Declarative-only adapter: `ecosystem/fret-plot/src/imui.rs`

## Historical Verification

The closeout slice passed on 2026-05-25:

```text
cargo fmt --check -p fret-plot
cargo check -p fret-plot
cargo check -p fret-plot --features imui
cargo nextest run -p fret-plot imui_adapter_stays_opt_in_and_declarative_only --no-fail-fast
# 1 focused test passed
git diff --check
```

Cookbook or workbench adoption was deliberately deferred. The vNext strategy also defers broader
plot work; any renewed authoring sugar requires a fresh proof-led lane.
