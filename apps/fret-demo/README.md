# fret-demo (Maintainer harness)

Native demo harness shell for the Fret workspace.

This crate is a maintainer behavior and integration harness, not a supported application tutorial.
See [example status](../../docs/examples/README.md) before treating any demo as API guidance.

This crate serves two maintainer-oriented purposes:

1) A **single binary demo selector** (`fret-demo`) that mirrors the web demo ID vocabulary.
2) A set of **per-demo binaries** under `src/bin/*` so demos can also be run as `--bin <name>` targets
   (useful for per-demo build iteration and isolating regressions).

## Run (native)

List available demo IDs:

```bash
cargo run -p fret-demo -- --list
```

Run a demo by ID (shell mode):

```bash
cargo run -p fret-demo -- todo_demo
cargo run -p fret-demo -- plot_demo
```

Run a demo as a dedicated bin target:

```bash
cargo run -p fret-demo --bin todo_demo
cargo run -p fret-demo --bin components_gallery
```

Use `fretboard-dev` when runner flags and profiles must stay consistent:

```bash
cargo run -p fretboard-dev -- dev native --bin todo_demo
```
