# IMUI List Box Container Proof v1 - Closeout Audit

Status: closed
Closed: 2026-05-25
Last updated: 2026-07-30

## Final Outcome

This lane shipped a narrow Dear ImGui `BeginListBox`-style container. `ListBoxOptions` owns only
container concerns: layout, scrolling, diagnostics identity, and multiselectable semantics. The
renderer stamps ListBox semantics and provides a scrollable vertical child host for existing
`selectable` and `multi_selectable` rows.

The container intentionally does not know item count, item keys, selected values, filtering,
typeahead, active-descendant policy, commands, virtualization, or overlay policy. It is a semantic
and scrolling host, not a generic collection abstraction.

## Durable Evidence

- Options contract: `ecosystem/fret-ui-kit/src/imui/options/containers.rs`
- Rendering and semantic host: `ecosystem/fret-ui-kit/src/imui/list_box_controls.rs`
- Thin writer facade: `ecosystem/fret-ui-kit/src/imui/facade_writer.rs`
- Composition proof:
  `ecosystem/fret-imui/src/tests/composition/layout_collections/region_containers/list_box.rs`

## Historical Verification

The closeout slice passed on 2026-05-25:

```text
cargo fmt --check -p fret-ui-kit -p fret-imui
cargo check -p fret-ui-kit --features imui
cargo nextest run -p fret-imui list_box_container_stamps_semantics_scroll_and_hosts_selectables --no-fail-fast
# 1 passed, 179 skipped
git diff --check
```

Future selection or collection behavior must start from a new proof-led follow-on and must not be
inferred from this container contract.
