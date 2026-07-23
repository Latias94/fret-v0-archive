# Retained Public Surface Exit v1 - TODO

Status: Closed (historical)
Last updated: 2026-07-23

## Closeout Decision (2026-07-23)

RPS-M0 through RPS-M3 record the completed compatibility-gating transition as historical
evidence. U9 supersedes its feature-preserving target by deleting the compatibility features and
the first-party retained helper. This lane must stay closed; future retained-runtime work belongs
to the vNext workstream, not to a renewed compatibility island.

## RPS-M0 - Contract Freeze

- [x] RPS-010 [owner=codex] [deps=none] [scope=docs/adr,docs/workstreams/retained-public-surface-exit-v1]
  Goal: Add ADR 0330 and freeze the retained runtime vs retained authoring boundary.
  Validation: ADR exists, ADR index/alignment include it, and workstream docs name gates.
  Evidence: `docs/adr/0330-retained-runtime-internal-and-compat-surface.md`
  Handoff: Implementation must match the ADR wording: retained runtime stays; retained authoring is compat-only.

## RPS-M1 - Feature-Gate Retained Authoring Root Exports

- [x] RPS-020 [owner=codex] [deps=RPS-010] [scope=crates/fret-ui/src/lib.rs]
  Goal: Keep `Invalidation` and `CommandAvailability` public while gating `Widget/*Cx` behind `compat-retained-widgets`.
  Validation: `cargo test -p fret-ui retained_widget_authoring_exports_are_compat_feature_gated`; `cargo check -p fret-ui`
  Evidence: `crates/fret-ui/src/lib.rs`
  Handoff: If another crate needs retained authoring, it must opt into the compatibility feature explicitly.

## RPS-M2 - Node Compatibility Island Opt-In

- [x] RPS-030 [owner=codex] [deps=RPS-020] [scope=ecosystem/fret-node]
  Goal: Make `fret-node/compat-retained-canvas` enable `fret-ui/compat-retained-widgets` explicitly and update policy wording.
  Validation: `cargo check -p fret-node --features compat-retained-canvas`
  Evidence: `ecosystem/fret-node/Cargo.toml`, `ecosystem/fret-node/src/lib.rs`
  Handoff: The next node slice should replace root retained imports with a named low-level adapter or delete more retained canvas code.

## RPS-M3 - Follow-On Adapter Decision

- [x] RPS-040 [owner=planner] [deps=RPS-030] [scope=docs/workstreams/fret-node-low-level-adapter-v1]
  Goal: Decide whether to continue the active node declarative lane or open a narrower `fret-node` adapter follow-on.
  Validation: Active/next lane has `WORKSTREAM.json` and first task.
  Evidence: `docs/workstreams/fret-node-low-level-adapter-v1/WORKSTREAM.json`
  Handoff: Do not expand this retained public-surface lane into the full node canvas rewrite.

## RPS-M4 - Historical Closeout

- [x] RPS-050 [owner=planner] [deps=RPS-040] [scope=docs/workstreams/retained-public-surface-exit-v1]
  Goal: Close the compatibility-gating lane as historical after U9 removes its feature-preserving
  target.
  Validation: `cargo nextest run -p fret-ui retained_widget_authoring_exports_are_not_root_exported --no-fail-fast`; `python3 tools/check_workstream_catalog.py`; `git diff --check`
  Evidence: `CLOSEOUT_AUDIT_2026-07-23.md`, `EVIDENCE_AND_GATES.md`, `HANDOFF.md`, `WORKSTREAM.json`
  Handoff: Remaining retained-runtime removal belongs in vNext U9 or a newly scoped follow-on;
  do not recreate the compatibility features.
