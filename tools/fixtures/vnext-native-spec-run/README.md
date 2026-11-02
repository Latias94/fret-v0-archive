# Public native Spec fixture

This independent workspace depends directly on `fret` alone, with the existing `desktop` feature.
Its library compiles the single-root counter, all two-through-eight heterogeneous initial-Window
families, and their typed public failure branches. Compiling these functions creates no OS Window.
Its functional dev profile matches the repository's optimization/debug/codegen settings, with
incremental compilation disabled so isolated consumer builds reuse the shared target efficiently.

```text
cargo check --offline --locked --all-targets --manifest-path tools/fixtures/vnext-native-spec-run/Cargo.toml
cargo run --offline --locked --manifest-path tools/fixtures/vnext-native-spec-run/Cargo.toml
```

The executable opens a native wgpu counter. Use its real Increment control and close the OS Window;
successful teardown prints `native Spec: Exited`. An operational handoff or retained shutdown is
reported separately and exits unsuccessfully. Native execution requires an admitted interactive
console. Compiler, CPU owner, OS/GPU, supervisor and packaged evidence are separate results; this
fixture is maintainer evidence, not a supported application-authoring release.
