# IMUI Table Header Owner Split v1 - Closeout Audit - 2026-05-25

Status: closed
Last updated: 2026-07-30

## Decision

The lane closed after moving private header behavior out of the table authoring parent without
changing public IMUI table names or runtime contracts. It extracted visible-label parsing,
sortable/plain header cells, sort indicators, trigger response assembly, and resize handling.

Later structural work split header-row orchestration from header-cell behavior. The current durable
boundary is:

- `table_controls.rs` owns the public entry point and delegates rendering;
- `table_controls/header.rs` and its private modules own label, sort, trigger, plain-cell, and
  resize behavior;
- `table_controls/header_row.rs` owns header-row construction and delegates individual cells to the
  header owner;
- `table_controls/render.rs` decides whether and when the header row is built.

The lasting result is a private header behavior owner, not the exact intermediate file layout from
2026-05-25.

## Durable Evidence

- Public entry and delegation:
  `ecosystem/fret-ui-kit/src/imui/table_controls.rs`.
- Header behavior owner:
  `ecosystem/fret-ui-kit/src/imui/table_controls/header.rs`.
- Header-row orchestration:
  `ecosystem/fret-ui-kit/src/imui/table_controls/header_row.rs`.
- Public compile coverage:
  `ecosystem/fret-ui-kit/tests/imui_table_smoke.rs`.
- Sortable and resizable interaction coverage:
  `ecosystem/fret-imui/src/tests/label_identity/table_headers/`.
- Plain-header non-activation coverage:
  `ecosystem/fret-imui/src/tests/composition/layout_collections/table/header/plain.rs`.

## Recorded Verification

The 2026-05-25 closeout recorded:

- `cargo check -p fret-ui-kit --features imui` passing;
- the focused sortable-header and resizable-column smoke tests passing (2 tests);
- sortable, resizable, and plain-header interaction tests passing (3 tests);
- formatting and whitespace checks passing, apart from pre-existing line-ending warnings.

These are historical closeout results. Current regression authority is the implementation and test
anchors above, not the removed migration source gate or workstream catalog.

## Residual Boundary

This lane added no public table API, sorting engine, sizing persistence, runtime table semantics, or
new behavior. Additive table behavior should start from a new proof-led follow-on.
