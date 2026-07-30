# IMUI Selectable Highlight Policy v1 - Closeout Audit

Status: closed
Closed: 2026-05-16
Last updated: 2026-07-30

## Final Outcome

`SelectableOptions::highlighted` adds an opt-in visual state for an enabled, unselected row. It
uses hover-style emphasis without changing `selected`, accessibility selected semantics,
focusability, click response, or popup-close behavior.

Selected styling wins when a row is both selected and highlighted. Disabled highlighted rows stay
muted and receive no forced hover background. The input-text picker represents its keyboard-active
candidate as `highlighted: active` while keeping `selected: checked`, avoiding false selected state
for callers and accessibility consumers.

The policy belongs to `fret-ui-kit::imui`; it did not change `fret-imui` or runtime contracts.

## Durable Evidence

- Public option and default: `ecosystem/fret-ui-kit/src/imui/options/controls.rs`
- Selectable behavior and rendering: `ecosystem/fret-ui-kit/src/imui/selectable_controls/entry.rs`
  and `ecosystem/fret-ui-kit/src/imui/selectable_controls/visual/palette.rs`
- Picker integration: `ecosystem/fret-ui-kit/src/imui/text_picker_controls.rs`
- Palette behavior tests: `ecosystem/fret-ui-kit/src/imui/selectable_controls/tests/palette.rs`
- Public surface smoke: `ecosystem/fret-ui-kit/tests/imui_selectable_smoke.rs`

## Historical Verification

The closeout slice passed on 2026-05-16:

```text
cargo fmt --package fret-ui-kit --check
cargo nextest run -p fret-ui-kit --features imui --test imui_selectable_smoke --no-fail-fast
# 1 passed
cargo nextest run -p fret-ui-kit --features imui selectable_palette --no-fail-fast
# 2 passed, 641 skipped
git diff --check
```

This lane did not add a selectable-flags mirror, span-all-columns, overlap, select-on-navigation,
ListBox chrome, or multi-select request/IO vocabulary. Broader selectable policy requires a new
proof-led follow-on.
