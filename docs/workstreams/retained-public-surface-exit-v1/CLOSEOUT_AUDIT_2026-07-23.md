# Retained Public Surface Exit v1 - Closeout Audit

Date: 2026-07-23
Status: Closed

## Objective

Resolve whether this 0.1 compatibility-gating lane remains an active implementation owner after
the vNext deletion-first architecture direction.

## Verdict

Close this lane as historical.

The original transition correctly made retained widget authoring opt-in while the remaining node
adapter migrated. That intermediate product is no longer the desired architecture. Under ADR 0330
and U9 of `fret-vnext-architecture-refactor-v1`, the compatibility features and `FixedSplit`
helper are deleted instead of maintained.

The retained runtime is still an open vNext concern, but this folder does not own it. U9 owns the
current code-free retained-graph and final static-dispatch work; a separate follow-on is required
for any newly identified concern outside that scope.

## Evidence

- `crates/fret-ui/src/lib.rs` contains the current root-export deletion assertion.
- `crates/fret-ui/src/tree/node_storage.rs` contains the sealed production `NodeKernel::Element`
  carrier with concrete `ElementHostWidget` storage.
- `apps/fret-examples/src/linked_cursor_demo.rs` composes the former split with declarative
  `Flex`.
- `tools/test_check_surface_policy.py` accepts the single-root Flex composition and rejects
  `FixedSplit`.
- `docs/adr/0330-retained-runtime-internal-and-compat-surface.md` records the deletion-first
  amendment.

## Current Gates

- `cargo nextest run -p fret-ui retained_widget_authoring_exports_are_not_root_exported --no-fail-fast`
- `cargo check -p fret-ui --no-default-features`
- `python3 tools/test_check_surface_policy.py`
- `python3 tools/check_workstream_catalog.py`
- `git diff --check`

## Boundary Decision

Do not reopen this lane to add a compat namespace, feature flag, or another retained split helper.
Those would recreate the temporary product that vNext deliberately removes. Preserve the older
documents as migration evidence, but route active retained-runtime changes to U9 or a newly scoped
follow-on with a fresh repro, gate, and evidence set.
