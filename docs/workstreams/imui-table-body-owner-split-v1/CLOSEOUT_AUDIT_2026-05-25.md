# IMUI Table Body Owner Split v1 - Closeout Audit - 2026-05-25

Status: closed
Last updated: 2026-07-30

## Decision

The lane closed after extracting table body construction from the public authoring parent without
changing table APIs or behavior. The slice moved cell and row wrapping behind a private body owner
and proved that sortable headers, resizable headers, hidden columns, pinned groups, and horizontal
scroll composition continued to behave as before.

Later structural work refined this ownership further. The current durable boundary is:

- `table_controls.rs` owns the public entry point and delegates rendering;
- `table_controls/body.rs` and its private modules own body cell and row wrappers;
- `table_controls/render/` owns render orchestration and body-row preparation;
- `table_controls/row_groups.rs` and its private modules own pinned/unpinned grouping and scroll
  composition;
- `table_controls/header.rs` remains a separate header behavior owner.

The lasting result is a thin authoring parent with private implementation owners, rather than the
exact intermediate file layout from 2026-05-25.

## Durable Evidence

- Public entry and delegation:
  `ecosystem/fret-ui-kit/src/imui/table_controls.rs`.
- Body wrappers:
  `ecosystem/fret-ui-kit/src/imui/table_controls/body.rs`.
- Render and row-group owners:
  `ecosystem/fret-ui-kit/src/imui/table_controls/render.rs` and
  `ecosystem/fret-ui-kit/src/imui/table_controls/row_groups.rs`.
- Separate header behavior:
  `ecosystem/fret-ui-kit/src/imui/table_controls/header.rs`.
- Public compile coverage:
  `ecosystem/fret-ui-kit/tests/imui_table_smoke.rs`.
- Interaction coverage:
  `ecosystem/fret-imui/src/tests/label_identity/table_headers/` and
  `ecosystem/fret-imui/src/tests/composition/layout_collections/table/header/`.

## Recorded Verification

The 2026-05-25 closeout recorded:

- `cargo check -p fret-ui-kit --features imui` passing;
- the focused sortable-header and resizable-column smoke tests passing (2 passed, 7 skipped);
- sortable, resizable, and plain-header interaction tests passing (3 passed, 176 skipped);
- formatting and whitespace checks passing, apart from pre-existing line-ending warnings.

These are historical closeout results. Current regression authority is the implementation and test
anchors above, not the removed migration source gate or workstream catalog.

## Residual Boundary

This lane added no public table API, sorting engine, sizing persistence, virtualization, reorder
policy, runtime semantics, accessibility contract, or new behavior. New table behavior should start
from a fresh proof-led follow-on.
