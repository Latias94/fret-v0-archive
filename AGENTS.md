# Repository Guidelines

## Project Context (what Fret is)

Fret is an experimental, **GPU-first** Rust UI framework converging first on editor-grade desktop
workbenches. The current branch is a source-breaking vNext replacement and is not a supported
application-authoring release. General-purpose UI remains a hypothesis until the editor kernel,
hosts, release graph, and an independent consumer are proven.

This repo is **docs/ADR-driven**: hard-to-change contracts are written down first to avoid late
rewrites. When in doubt, prefer contract evidence over local intuition.

## Start here (quick context pointers)

- Project positioning (user-facing): `README.md`
- Canonical docs index: `docs/README.md`
- Architecture overview: `docs/architecture.md`
- “Open-this-while-working” index: `docs/golden-architecture.md`
- UI closure map (contracts -> code -> tests): `docs/ui-closure-map.md`
- Current contract/code state: `docs/adr/IMPLEMENTATION_ALIGNMENT.md`
- Active execution: `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`
- Deferred shadcn ecosystem status: `docs/shadcn-declarative-progress.md`
- Diagnostics + scripted repros: `docs/ui-diagnostics-and-scripted-tests.md`
- `repo-ref/` policy + pinned SHAs: `docs/repo-ref.md`

## Architecture & Boundaries (non-negotiable)

- `crates/fret-ui` is a **mechanism/contract** layer, not a component policy layer.
- Interaction state machines belong in `ecosystem/fret-ui-headless`; design-system-neutral
  composition belongs in `ecosystem/fret-ui-primitives`; visual defaults belong in recipe crates
  such as `ecosystem/fret-ui-shadcn` and `ecosystem/fret-ui-material3`. `fret-ui-kit` is a frozen
  migration input, not an owner for new policy.
- Reference stack (behavior outcomes): APG (keyboard/focus) + Radix (overlay semantics) + Floating UI
  (placement vocabulary) + cmdk (command palette details). See `docs/reference-stack-ui-behavior.md`.
- The ordinary public control plane is limited to the twelve nouns frozen by ADR 0334:
  `Entity`, `View`, `ViewCx`, `UpdateCx`, `RenderOnce`, `ComponentCx`, `IntoElement`, `Resource`,
  `Extension`, `ExtensionPoint`, `Task`, and `Subscription`.
- Do not add compatibility layers, a second prelude, or new broad ecosystem work while the vNext
  release gates remain open.

## Project Structure & Module Organization

- Canonical overview: `docs/README.md` and `docs/repo-structure.md`.
- `crates/`: portable values, runtime ownership, UI mechanisms, render contracts and implementations,
  target hosts, accessibility, fonts, and localization.
- `ecosystem/`: the `fret` composition root plus headless, primitive, recipe, docking, asset, and icon
  packages. Many 0.1 aggregate packages remain frozen migration inputs and are not target owners.
- `apps/`: Runnable apps / end-to-end harness shells (in the workspace, excluded from `default-members`).
  Treat them as behavior and migration evidence, not public authoring examples.
- `docs/`: Documentation-driven design; ADRs live in `docs/adr/`.
- `tools/`: Scripts and maintenance utilities (e.g. layering checks).
- `repo-ref/`: Pinned upstream references (not required to build; do not treat as dependencies).
- `assets/`, `themes/`, `screenshots/`: Non-code assets.
- `.fret/`: Project-scoped local state. Some files (e.g. `.fret/settings.json`, `.fret/keymap.json`) may be checked into VCS per ADRs.

## Build, Test, and Development Commands

- `cargo build`: build the full workspace.
- `cargo run -p fret-demo --bin todo_demo`: run a specific native demo (writes to `.fret/`).
- `cargo run -p fretboard-dev -- dev native --bin todo_demo`: internal native demo runner.
- `cargo run -p fretboard-dev -- dev web --demo ui_gallery`: internal web gallery runner.
- Do not teach the current scaffold as a supported public path until U22 replaces it atomically.
- `cargo test --workspace`: run all tests (may be sparse early on).
- Prefer `cargo nextest run` when available for faster test execution.
- `cargo fmt`: format code with rustfmt.
- `cargo clippy --workspace --all-targets -- -D warnings`: lint (treat warnings as errors).
- `python3 tools/check_layering.py`: enforce workspace crate boundary rules (see `docs/dependency-policy.md`).

Toolchain is pinned via `rust-toolchain.toml` (Rust 1.92) and the workspace uses Rust 2024 edition.

## Coding Style & Naming Conventions

- Follow standard Rust style (4-space indentation; rustfmt as the source of truth).
- Names: crates `fret-*`, modules/functions `snake_case`, types `UpperCamelCase`.
- Prefer workspace-managed deps in root `Cargo.toml` (`[workspace.dependencies]`).
- Respect layering: keep `fret-core` free of `wgpu`, `winit`, and layout engines (see `docs/dependency-policy.md`).

## Testing Guidelines

- Unit tests: place near code with `#[cfg(test)] mod tests { ... }`.
- Integration tests: `crates/<crate>/tests/*.rs`.
- Name tests with intent (e.g. `selection_extends_to_word_boundary`).

## Commit & Pull Request Guidelines

- Use Conventional Commits seen in history: `feat(scope): ...`, `fix(scope): ...`, `docs(adr): ...`.
- PRs should include: motivation, linked issue/ADR (if changing contracts), and UI screenshots/GIFs when behavior changes.
- Before opening: run `cargo fmt`, `cargo clippy ...`, and `cargo test --workspace`.

## Documentation & ADR Workflow

- Treat ADRs as the source of truth for cross-crate contracts.
- If you change a “hard-to-change” behavior (input, focus, docking, text, rendering boundaries), update or add an ADR in `docs/adr/`.
- Keep the compact ADR implementation alignment page up to date:
  - When you implement/refactor behavior covered by an ADR, update the corresponding row in `docs/adr/IMPLEMENTATION_ALIGNMENT.md`.
  - Mark one of: `Aligned`, `Aligned (with known gaps)`, `Partially aligned`, `Not implemented`.
  - Add 1–3 evidence anchors (file paths / key functions / tests) or clearly describe the missing pieces.

## Documentation Language

- Write repository documentation and code comments in English.
