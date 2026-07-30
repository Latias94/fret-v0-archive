---
type: "Verification Evidence"
title: "vNext U8-U9 and documentation governance checkpoint"
description: "Verified Window publication teardown, sealed retained virtual-list host state, bounded migration gates, and a vNext-only public documentation graph after deleting redundant historical execution material."
timestamp: 2026-07-30T09:59:53Z
record_id: "cb2ed61747e14bdc91dc1293c6b31539"
resource: "docs/workstreams/fret-vnext-architecture-refactor-v1/EVIDENCE_AND_GATES.md"
tags: ["fret", "vnext", "u8", "u9", "documentation-governance"]
status: "verified"
producer_id: "codex-vnext-integration"
run_id: "2026-07-30-u8-u9-doc-governance"
related_plan: "docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md"
git_branch: "refactor/fret-vnext-architecture"
verified_by: "fret-ui 1340/1340; authoring 8/8; policy 20/20; retention 170/170"
---

# Verification

This checkpoint verifies the current U8 publication path, the first U9 retained-state extraction,
and the repository documentation-governance reset. It does not close either unit.

# Result

- Window publication owns stable placement identity, exact Entity/Resource dependencies, handler
  membership, and panic-isolated shutdown. Legacy typed element values are detached from both frame
  buffers and dropped entry by entry so one panicking destructor cannot skip later entries.
- Retained virtual-list host data now lives in a sealed two-frame kernel store. The production
  retention scan reports exactly two remaining arbitrary typed-state debts:
  `WindowElementState.next_state` and `WindowElementState.rendered_state`.
- The root facade exposes the vNext authoring nouns through a downstream-only fixture. The legacy
  surface gate is monotonic, detects public re-exports, and binds its scanner contract to immutable
  rule digests.
- Public documentation now teaches only the vNext direction. Redundant audits, parity journals,
  superseded plans, migration ledgers, and historical workstream execution files were deleted;
  active manifests and one canonical closeout per retained historical lane remain discoverable.

# Evidence

- `cargo nextest run -p fret-ui --lib`: 1,340 passed.
- `cargo nextest run -p fret --no-default-features`: 77 passed.
- `python3 tools/test_vnext_authoring.py`: 8 passed.
- `python3 tools/test_vnext_facade_authoring.py`: passed.
- `python3 tools/test_legacy_surface_policy.py`: 20 passed.
- `python3 tools/test_check_code_retention_zones.py`: 170 passed.
- `python3 tools/check_code_retention_zones.py --root .`: passed with exactly two declared debts.
- Layering, topology, ADR supersession, workstream state, skill, formatting, Clippy, and whitespace
  gates passed at this checkpoint.

# Follow-up

Complete the U9 ownership split instead of replacing the two generic maps with another erased
container. Add placement-owned retry interest for missing required Resources, finish the remaining
U8 publication/external-authoring evidence, then continue in plan order through U25 and U10.

# Citations

- [Current evidence and gates](../../../../workstreams/fret-vnext-architecture-refactor-v1/EVIDENCE_AND_GATES.md)
- [Current unit checklist](../../../../workstreams/fret-vnext-architecture-refactor-v1/TODO.md)
- [vNext architecture plan](../../../../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md)
- [Implementation alignment](../../../../adr/IMPLEMENTATION_ALIGNMENT.md)
