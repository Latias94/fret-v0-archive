# Retained Public Surface Exit v1 - Handoff

Status: Closed (historical)
Updated: 2026-07-23

## Closeout State

The feature-gated compatibility transition documented here is complete historical evidence, not an
active implementation target. U9 of the vNext architecture work deletes its temporary product:

- `compat-retained-widgets` and `compat-retained-canvas` no longer exist.
- `FixedSplit` no longer exists; first-party composition uses declarative `Flex`.
- `crates/fret-ui/src/lib.rs` locks the absence of retained authoring root exports.
- Production `Node` uses a sealed `NodeKernel::Element` carrier; the remaining retained-runtime
  removal is owned by U9, not this historical lane.

## Current Closeout Gates

Recorded in `EVIDENCE_AND_GATES.md` and the closeout audit:

- `cargo nextest run -p fret-ui retained_widget_authoring_exports_are_not_root_exported --no-fail-fast`
- `cargo check -p fret-ui --no-default-features`
- `python3 tools/test_check_surface_policy.py`
- `python3 tools/check_workstream_catalog.py`
- `git diff --check`

## Historical Gates

The 2026-05 feature-gate commands remain in `EVIDENCE_AND_GATES.md` as historical proof only.
They intentionally do not describe current code and must not be restored as a future gate set.

## Future Ownership

The active owner is `docs/workstreams/fret-vnext-architecture-refactor-v1/`, U9. Start a narrower
follow-on only if fresh evidence identifies a distinct retained-runtime concern. Do not reopen this
lane to reintroduce a feature-gated retained widget API.
