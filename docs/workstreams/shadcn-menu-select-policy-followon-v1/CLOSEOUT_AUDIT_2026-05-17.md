# shadcn Menu/Select Policy Follow-on v1 - Closeout Audit

Status: closed
Closed: 2026-05-17
Last updated: 2026-07-30

## Decision

This lane resolved one source-backed Select contract: pointer-open initializes navigation at the
selected item, or the first enabled item when no value is selected. Fret retains tree focus on the
listbox container and mirrors that item through `active_descendant`; with no selected value,
pointer-open starts at Apple and the first ArrowDown advances to Banana.

The translation follows the reference stack:

- shadcn v4 composes Radix Select;
- Radix opens from pointer-down, focuses the selected item after positioning, records the first
  valid item as the no-value fallback, and advances ArrowDown after the focused item;
- Base UI corroborates selected or highlighted state as the navigation anchor.

Fret therefore removed the pointer-only override that cleared the initial active row while keeping
its container-focus model.

## Durable Evidence

- shadcn wrapper: `repo-ref/ui/apps/v4/registry/new-york-v4/ui/select.tsx`.
- Radix behavior: `repo-ref/primitives/packages/react/select/src/select.tsx`.
- Base UI navigation and selection:
  `repo-ref/base-ui/packages/react/src/select/root/SelectRoot.tsx`,
  `repo-ref/base-ui/packages/react/src/select/item/SelectItem.tsx`, and
  `repo-ref/base-ui/packages/react/src/select/root/SelectRoot.test.tsx`.
- Implementation and focused unit coverage: `ecosystem/fret-ui-shadcn/src/select.rs`, including
  `select_pointer_open_arrow_down_moves_active_descendant` and
  `select_grouped_pointer_open_arrow_down_moves_active_descendant`.
- Original integration regression:
  `ecosystem/fret-ui-shadcn/tests/select_keyboard_navigation.rs`.
- Shared entry-focus boundaries: `ecosystem/fret-ui-headless/src/entry_focus.rs` and
  `ecosystem/fret-ui-kit/src/primitives/menu/root.rs`.

## Recorded Verification

The 2026-05-17 closeout recorded the Select integration test, both focused pointer-open unit tests,
the headless entry-focus tests, the UI-kit initial-focus tests, layering checks, formatting, and
whitespace checks passing. These are historical results; current code and tests are authoritative.

## Follow-On Boundary

No broader extraction was justified by this single failure. Roving/typeahead collection policy,
submenu grace and focus transfer, or dismissal and focus restore should start only from a fresh
cross-surface repro. Visual Select or Combobox redesign is a separate concern.
