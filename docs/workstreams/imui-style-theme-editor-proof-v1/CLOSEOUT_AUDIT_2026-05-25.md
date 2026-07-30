# IMUI Style Theme Editor Proof v1 - Closeout Audit - 2026-05-25

Status: closed
Last updated: 2026-07-30

## Decision

The lane closed after proving an editor-owned theme preset workflow without adding Dear ImGui's
runtime-global style model to Fret. The durable product contract is:

- stable preset identity, labels, and key parsing belong to `fret-ui-editor`;
- switching from the dense preset back to the default preset resets dense-only numeric tokens;
- `EditorThemePresetPicker` is a declarative control with `ListBox` / `ListBoxOption` semantics;
- the IMUI entry point is a one-hop adapter over that control;
- the canonical editor-notes inspector and its device shell share the same preset model and picker.

Fret did not add `ImGuiStyle`, `GetStyle`, `PushStyleVar`, or a runtime-global mutable style stack.

## Durable Evidence

- Preset model and reversible installation:
  `ecosystem/fret-ui-editor/src/theme.rs` and
  `ecosystem/fret-ui-editor/src/theme/tests/preset_baseline.rs`.
- Declarative picker:
  `ecosystem/fret-ui-editor/src/controls/editor_theme_preset_picker.rs`.
- Thin immediate-style adapter:
  `ecosystem/fret-ui-editor/src/imui/controls.rs` and
  `ecosystem/fret-ui-editor/tests/imui_surface_policy.rs`.
- Canonical product integration:
  `apps/fret-examples/src/editor_notes_demo.rs` and
  `apps/fret-examples/src/editor_notes_device_shell_demo.rs`.
- Product-surface regression coverage:
  `apps/fret-examples/tests/imui_editor_workbench_golden_path_surface.rs` and
  `apps/fret-examples/tests/editor_notes_device_shell_surface.rs`.

## Recorded Verification

The 2026-05-25 closeout recorded:

- `cargo check -p fret-ui-editor --features imui` passing;
- 189 `fret-ui-editor` tests passing, including preset semantics, reversible replay, default-token
  reset, and thin-adapter checks;
- two canonical workbench surface tests and two device-shell surface tests passing;
- two preset-key parser tests passing;
- `cargo check -p fret-demo --bin imui_editor_workbench_demo` passing;
- formatting and whitespace checks passing, apart from pre-existing line-ending warnings.

These are historical closeout results. Current regression authority is the code and test anchors
above, not the removed migration source gate or workstream catalog.

## Follow-On Rule

Additional theme tooling should start as an editor-owned follow-on. Runtime theme mechanics require
new ADR-backed mechanism evidence; this closed lane is not authority for a global style stack or an
arbitrary token editor.
