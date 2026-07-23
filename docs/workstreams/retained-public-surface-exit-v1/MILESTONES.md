# Retained Public Surface Exit v1 - Milestones

Status: Closed (historical)
Last updated: 2026-07-23

M0 through M3 describe the state accepted on 2026-05-25. They are retained as evidence only; the
compatibility features they mention are intentionally absent from current code.

## M0 - ADR Accepted

Exit criteria:

- ADR 0330 exists and is accepted.
- ADR README and implementation alignment matrix reference it.

Status: Complete.

## M1 - Default Root Surface Shrunk

Exit criteria:

- `Widget`, `EventCx`, `CommandCx`, `CommandAvailabilityCx`, `LayoutCx`, `PrepaintCx`,
  `PaintCx`, and `SemanticsCx` are feature-gated.
- `Invalidation` and `CommandAvailability` remain available by default.
- Source-policy test proves the export shape.

Status: Complete.

## M2 - Node Compat Island Explicit

Exit criteria:

- `fret-node/compat-retained-canvas` enables `fret-ui/compat-retained-widgets`.
- Node retained canvas compatibility still compiles.
- Policy wording no longer calls retained root exports stable/default authoring API.

Status: Complete.

## M3 - Adapter Follow-On Assigned

Exit criteria:

- Node low-level adapter migration has an owner lane.
- This lane does not grow into a full node graph rewrite.

Status: Complete.

Evidence:

- `docs/workstreams/fret-node-low-level-adapter-v1/WORKSTREAM.json`

## M4 - Historical Closeout

Exit criteria:

- The old feature-gated compatibility target is explicitly marked superseded by the vNext
  deletion-first direction.
- Current gates prove retained authoring is not a root export and the workstream catalog reflects
  a closed lane.
- A dated closeout audit names the current owner and forbids reopening this lane as a
  compatibility product.

Status: Complete (2026-07-23).
