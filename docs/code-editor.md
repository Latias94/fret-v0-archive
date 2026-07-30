# Code Editor Subsystem Status

The code-editor crates preserve valuable editor-grade text behavior, but their current widget
construction belongs to the frozen 0.1 application generation. There is no supported vNext editor
authoring recipe yet. This page records durable subsystem contracts and migration gates without
teaching the retired UI context.

## Package Responsibilities

- `fret-code-editor-buffer`: document identity, revisions, byte-indexed edits, transactions, and
  selections.
- `fret-code-editor-view`: display projection, wrapping, folds, inlays, diagnostics, decorations,
  gutter markers, and semantic-token payloads.
- `fret-code-editor`: input, selection, paint, accessibility projection, caches, and performance
  observations.
- `fret-syntax`: optional syntax infrastructure.

The editor remains an ecosystem subsystem. Text input, IME, focus, semantics, scrolling, and paint
mechanisms stay in their core owners.

## Durable Data Contracts

Document positions and feature payloads use UTF-8 byte ranges plus explicit document and revision
identity. Producers must republish payloads after edits or document replacement; the editor must
not guess how stale diagnostics, folds, inlays, or semantic tokens should remap.

The subsystem exposes editor-specific boundary policy from its own crate:

```rust
use fret_code_editor::TextBoundaryMode;
```

Use identifier boundaries for code-like movement and Unicode word boundaries for prose. Do not
move this policy into the runtime or make language-specific behavior a global setting.

## Commands and Interaction

Focused local history uses `edit.undo` / `edit.redo`. If the focused editor does not handle those
commands, routing may continue to the active document or workspace owner. Command IDs are stable
semantic values; callback code is not part of the retained command product.

Editable, read-only, and disabled modes must differ consistently across keyboard input, pointer
selection, clipboard commands, IME, focus, semantics actions, and assist requests.

## Assist Payloads

Completion, hover, signature, and code-action requests carry document revision, selection, display
position, and stable request identity. Results carry IDs and data, not application callbacks or
recipe UI. Validation rejects stale revisions and invalid ranges before a result becomes visible.

Overlay policy stays above the editor mechanism:

- dismissal and focus restoration;
- placement, collision, and sizing;
- listbox and combobox navigation;
- product-specific lightbulb, menu, and documentation recipes.

## vNext Ownership Target

- Editor document and view state use explicit `Entity` owners.
- The stateful surface implements `View`; stateless chrome lowers through `IntoElement`.
- Language services, workspace indexes, and theme/token services are scoped Resources.
- Commands, node types, and assist providers are Extension contributions with stable IDs.
- Retained input and semantics products contain HandlerIds plus sealed metadata, never callbacks.
- Window tear-out preserves document Entity identity and republishes the editor placement in the
  destination Window.

## Performance and Diagnostics

Preserve explicit observations for cache occupancy, retained memory, layout/paint work, visible
rows, shaped text, scene payload, and worst-frame time. Broad rewrites require p50, p95, maximum,
and local-edit evidence against representative large files. A fast empty editor is not sufficient
proof.

## Migration Exit Gates

- one Entity-backed document/view-state authority path;
- vNext View and handler integration without retained callback code;
- IME, selection, accessibility, focus, scrolling, and overlay behavior parity;
- code-free caches across live-code quiescence;
- independent application proof through the public facade and host;
- measured large-document, soft-wrap, diagnostics, and local-edit workloads.

Until those gates close, gallery pages and demos are internal behavior evidence rather than public
examples.

## Evidence

- [UI closure map](./ui-closure-map.md)
- [Text input and IME](./adr/0012-keyboard-ime-and-text-input.md)
- [Text editing state](./adr/0044-text-editing-state-and-commands.md)
- [Text geometry](./adr/0045-text-geometry-queries-hit-testing-and-caret-metrics.md)
- [Owned runtime code](./adr/0336-owned-runtime-code-and-code-free-retention.md)
- [Handler contexts](./adr/0341-capability-scoped-ui-handler-contexts.md)
