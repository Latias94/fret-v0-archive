# `fret-app`

Application composition glue for Fret apps during the vNext migration.

## vNext migration boundary

`fret-runtime::Application` is the only vNext application container. The `App` type in this crate
is an unpublished, independent legacy island kept only for unmigrated consumers until U23; it is
not an adapter, alias, or extension point for the concrete runtime.

New and migrated callers use [`install_default_ui_services`](src/defaults.rs) and the settings,
keymap, menu, locale, and config-watcher helpers with `Application` directly. The portable
runtime constructor intentionally installs no UI policy, and target hosts must not install these
defaults. Extensions use the transactional `fret-runtime::Extension` contract; the retired
app-owned Plugin registrar is not a second integration path. U15 will replace this temporary
composition owner with `fret` Extensions.

The legacy modules continue to characterize old behavior while concrete helpers wire commands,
config files, settings, menu integration, and UI defaults into first-party migration surfaces.

It should remain:

- backend-agnostic (no direct `winit`/`wgpu`/`web-sys` dependencies),
- portable across native + web runners (behavioral contracts live in ADRs),
- and free of UI policy (policy-heavy behavior belongs in ecosystem component crates).

## Async policy (v1)

This crate may integrate with async work at the app boundary (background tasks, I/O, network), but
it must not require a specific async runtime in its **public contract surface**. Prefer app-owned
dispatch/execution through `fret-runtime` capabilities and message/effect loops.

## Module ownership map (v1)

- `app` — the isolated legacy `App` runtime entrypoint
- `defaults` — temporary concrete `Application` UI-default composition for U7-U15
- `settings` — settings file schema + load/apply helpers (`.fret/settings.json`)
- `keymap` — layered keymap loading/merging and default bindings (`keymap.json`)
- `menu`, `menu_bar` — menu model wiring + OS/in-window menubar sync helpers
- `config_files`, `config_watcher` — layered config paths and file change watching
- `dock_layout_file` — persistence helpers for docking layouts
- `drag` — app-owned drag glue used by docking/menu integration
- `core_commands` — baseline commands (app-level “golden path” command registry)
- `app_display_name` — display name plumbing for UI surfaces (e.g. menu role titles)
- `when_expr` — `when` gating helpers at the app layer (complements `fret-runtime`)
- `font_catalog_cache` — app-level font catalog caching glue (bridges runtime and render/text systems)

If you need to add something new:

1. If it is a backend binding, it does not belong here (put it in `fret-launch`/runner/backends).
2. If it is UI interaction policy, it does not belong here (put it in ecosystem crates).
3. If it changes a hard-to-change contract, link an ADR and add a gate.
