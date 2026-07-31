# Apps (Runnable harnesses)

`apps/` contains runnable binaries and end-to-end harness shells that exercise the full stack.
These are not stable library surfaces; they exist to prove contracts, capture diagnostics, and provide
maintainer repro targets.

There is no supported application onboarding path in `apps/` while vNext migration is active. See
[example status](../docs/examples/README.md) before using an app as architecture evidence.

## Maintainer Entry Points

- [`apps/fretboard`](./fretboard) is the repository-only CLI for demo discovery, diagnostics, and
  maintenance workflows.
- [`apps/fret-cookbook`](./fret-cookbook) contains focused frozen-0.1 behavior probes.
- [`apps/fret-ui-gallery`](./fret-ui-gallery) is the component conformance and diagnostics app.
- [`apps/fret-demo`](./fret-demo) is the broad native demo harness shell.
- [`apps/fret-demo-web`](./fret-demo-web) is the web/wasm harness shell.

Discover runnable probes with `cargo run -p fretboard-dev -- list native-demos --all` or
`cargo run -p fretboard-dev -- list cookbook-examples --all`.

## How these fit together

- [`apps/fret-examples`](./fret-examples) is shared harness code used by demo shells; it is not intended to be run directly.
- The public CLI source lives under `crates/fretboard`; it currently owns project utilities, not
  application scaffolding.
- Many other `apps/*` crates are maintainer tools (stress harnesses, debug utilities, diagnostics exporters).
