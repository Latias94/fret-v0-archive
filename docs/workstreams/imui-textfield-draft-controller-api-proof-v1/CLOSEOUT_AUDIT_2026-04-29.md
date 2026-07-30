# ImUi TextField Draft Controller API Proof v1 - Closeout Audit - 2026-04-29

Status: closed
Last updated: 2026-07-30

## Decision

The admitted v1 surface is the opaque `TextFieldDraftController` operation handle in
`fret-ui-editor`. It is sufficient for app-authored commit and discard affordances on a buffered
`TextField` whose blur policy preserves the draft.

The durable contract is deliberately narrow:

- the controller commits or discards through the field's buffered session semantics;
- it does not expose the internal draft `Model<String>`;
- unbound operations are no-ops;
- the editor-notes proof uses app-owned `Commit draft` and `Discard draft` controls;
- runtime contracts, generic IMUI helpers, persistence, dirty-close, command-bus integration, and
  generic document state remain outside this API.

## Durable Evidence

- Public control surface:
  `ecosystem/fret-ui-editor/src/controls/text_field.rs`.
- Buffered controller implementation and unit coverage:
  `ecosystem/fret-ui-editor/src/controls/text_field/buffered/`.
- Public compile/default coverage:
  `ecosystem/fret-ui-editor/tests/text_field_api_smoke.rs`.
- App-authored controls:
  `apps/fret-examples/src/editor_notes_demo.rs`.
- Product-surface proof:
  `apps/fret-examples/tests/editor_notes_editor_rail_surface.rs`.
- Reproducible diagnostic script:
  `tools/diag-scripts/ui-editor/editor-notes-demo/editor-notes-demo-draft-controller-proof.json`.

## Recorded Verification

The 2026-04-28 and 2026-04-29 closeout evidence recorded:

- draft-controller and default-option focused tests passing;
- editor rail and device-shell surface tests passing after a cold-cache timeout was rerun;
- diagnostic script schema validation passing;
- a launched `editor_notes_demo` diagnostic run passing with run id `1777427121868`;
- final bundle metadata containing one window, 36 unique test ids, no duplicate test ids, and 32
  snapshots;
- formatting and whitespace checks passing.

The generated diagnostic pack and AI packet were local build artifacts and are not retained as
repository history. Current regression authority is the code, tests, and diagnostic script above,
not the removed migration source gate or workstream catalog.

## Follow-On Rule

Do not reopen this lane for persistence, workspace dirty-close prompts, command/menu/keymap wiring,
clipboard behavior, generic document state, or public `fret-ui`, `fret-ui-kit::imui`, or `fret-imui`
surface growth. Each requires a narrower proof-led follow-on.
