# IMUI Editor Workbench Golden Path v1 - Closeout Audit

Status: closed
Closed: 2026-05-25
Last updated: 2026-07-30

## Final Outcome

This lane established a runnable product-facing editor workbench proof at
`imui_editor_workbench_demo`. The route owns its application shell and mounts
`editor_notes_demo::EditorNotesDemoView` directly; it does not forward to
`workspace_shell_demo::run()`.

The proof also established an ownership boundary:

- `apps/fret-examples` owns demo composition and application-owned collection behavior;
- workspace, docking, runner, and real-host behavior remain with their mechanism owners;
- DevTools and diagnostics surfaces own Demo/Metrics/Debug discovery;
- generic IMUI policy stays in `fret-ui-kit::imui`, while `fret-imui` remains thin;
- ListBox, plot, theme, and table work proceeds only through narrow proof-led owners rather than
  widening the workbench route into a framework policy owner.

This is historical integration evidence, not current onboarding guidance. The vNext program may
migrate or remove the old authoring path while preserving the characterized workflow behavior.

## Durable Evidence

- Workbench composition: `apps/fret-examples/src/imui_editor_workbench_demo.rs`
- Reused editor workflow: `apps/fret-examples/src/editor_notes_demo.rs`
- Direct runnable binary: `apps/fret-demo/src/bin/imui_editor_workbench_demo.rs`
- Route, composition, theme-picker, and discovery assertions:
  `apps/fret-examples/tests/imui_editor_workbench_golden_path_surface.rs`
- CLI discovery surface and tests: `apps/fretboard/src/demos.rs`
- DevTools discovery surfaces: `apps/fret-devtools/src/native.rs` and
  `apps/fret-devtools-mcp/src/native.rs`

## Historical Verification

The final closeout on 2026-05-25 recorded these focused results:

```text
cargo fmt --check -p fret-examples -p fret-demo -p fret-ui-editor -p fret-ui-kit -p fret-imui -p fret-plot
cargo nextest run -p fret-examples --test imui_editor_workbench_golden_path_surface --no-fail-fast
# 2 passed
cargo check -p fret-demo --bin imui_editor_workbench_demo
cargo nextest run -p fretboard-dev demos::tests::tool_apps_list_names_first_open_routes demos::tests::tool_apps_json_value_exposes_stable_machine_readable_shape --no-fail-fast
# 2 passed
cargo nextest run -p fret-devtools devtools_demo_metrics_debug_lines_surface_canonical_routes --no-fail-fast
# 1 passed
cargo nextest run -p fret-devtools-mcp mcp_first_open_resource_text_surfaces_imui_product_chain --no-fail-fast
# 1 passed
git diff --check
```

The lane did not prove real Wayland compositor acceptance, broad performance closure, or a general
collection-helper abstraction. Any new product depth or API sugar requires a fresh follow-on with
its own repro, gate, and evidence.
