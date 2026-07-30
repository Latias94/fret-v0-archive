# Fretboard CLI Fearless Refactor v1 - Closeout

Status: closed
Last updated: 2026-07-30

## Final Outcome

This pre-release reset replaced repo-owned manual argument parsing with one typed top-level `clap`
tree. The `assets`, `config`, `dev`, `hotpatch`, `new`, and `theme` families enter through that tree;
`diag` remains delegated to the typed contract owned by `crates/fret-diag`.

The lasting ownership rule is:

- `apps/fretboard/src/cli/contracts.rs` owns the top-level command enum and shared root arguments;
- `apps/fretboard/src/cli/cutover.rs` dispatches parsed commands without duplicating parsing;
- family-local `contracts.rs` modules own their parser types;
- `apps/fretboard/src/cli/help.rs` renders root help from the executable contract and adds only
  curated examples;
- compatibility-only aliases are deleted rather than forwarded.

The `init` alias was deleted, and scaffold creation is exposed as the typed `new` command. The
current thin integration lives in `apps/fretboard/src/scaffold.rs`; the scaffold contract itself is
owned by the lower `fretboard` library.

## Durable Evidence

- Top-level contract and its parser tests: `apps/fretboard/src/cli/contracts.rs`
- Dispatch boundary: `apps/fretboard/src/cli/cutover.rs`
- Contract-derived help and deletion assertions: `apps/fretboard/src/cli/help.rs`
- Scaffold integration: `apps/fretboard/src/scaffold.rs`
- Representative family contracts:
  `apps/fretboard/src/assets/contracts.rs`, `apps/fretboard/src/config/contracts.rs`,
  `apps/fretboard/src/dev/contracts.rs`, `apps/fretboard/src/hotpatch/contracts.rs`, and
  `apps/fretboard/src/theme/contracts.rs`

## Historical Verification

The closeout slice passed on 2026-03-26:

```text
cargo nextest run -p fretboard-dev cli::contracts::tests:: cli::help::tests:: scaffold::tests::
target/debug/fretboard --help
target/debug/fretboard-dev new --help
target/debug/fretboard-dev new hello --help
target/debug/fretboard init todo  # expected rejection
```

These results preserve the CLI ownership decision; they are not a promise that historical command
spelling is part of the vNext public framework surface. Future command families should keep the
same typed, family-owned structure and obtain new focused evidence rather than reopening this lane.
