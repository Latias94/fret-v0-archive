# `fret-runtime`

Portable application runtime, contracts, and value types shared across the Fret workspace.

This crate sits between:

- the **portable vocabulary** (`fret-core`),
- the **UI runtime substrate** (`fret-ui`),
- the temporary **legacy app compatibility crate** (`fret-app`),
- and the **backend glue** (launchers/runners that drain effects and drive scheduling).

It must remain backend-agnostic and avoid forcing a specific async runtime.

## Async policy (v1)

The contract surface in this crate must not require Tokio (or any specific executor).
`Application` owns async lifecycle admission and the runtime boundary communicates with executor
drivers through explicit messages, completions, and effects.

See `docs/architecture.md` and ADR 0335 for the current ownership policy.

## Module ownership map (v1)

- `effect` — portable effect vocabulary (what the UI/app requests; runners drain/execute)
- `application` — the concrete portable `Application` owner and lifecycle coordinator
- `entity`, `owner`, `code_epoch` — generational state/code identity and teardown ownership
- `resource`, `extension` — scoped shared state and transactional global extension points
- `task`, `subscription`, `task_group` — owner-bound asynchronous lifecycle carriers
- `execution` — dispatcher/inbox draining traits and types (runner-owned scheduling boundary)
- `command`, `commands` — command IDs, registries, metadata (keymap/menu integration)
- `keymap`, `when_expr` — keybinding formats and `when` gating expression vocabulary
- `input` — input dispatch phases/default actions and portable shortcuts vocabulary
- `capabilities` — capability signals and execution capabilities (portability modeling)
- `menu` — portable menu model + file formats (roles/system menus)
- `window_*` — window-scoped services and snapshots used by app + UI (metrics, gating, arbitration, text snapshots)
- `platform_*` — portability-facing platform query contracts (completion, text input queries)
- `font_*`, `text_interaction_settings` — font catalog bootstrap/cache and text interaction defaults
- `docking_settings`, `drag`, `interaction_diagnostics`, `time` — small supporting modules

The `model` module is frozen 0.1 migration inventory behind the default-off `legacy-model`
selector. Existing old consumers select it at their dependency edge. With it disabled, the module,
Application's legacy model storage/accessors and Model-specific inbox method are absent from
compilation (see [`ui_services.rs`](src/application/ui_services.rs)).
Ordinary inbox redraw/effects remain available. With it enabled, the actual live Model count still
blocks epoch-zero. New state belongs in `Entity<T>` or scoped `Resource` ownership; U9b/U23 delete
the selector and old implementation before publication. This unpublished migration selector adds
no ordinary facade feature or supported legacy release profile.

If you need to add something new:

1. If it is an OS binding, it does not belong here (put it in a backend crate).
2. If it is UI policy, it does not belong here (put it in ecosystem crates).
3. If it is a hard-to-change contract, link an ADR and add a regression gate.
