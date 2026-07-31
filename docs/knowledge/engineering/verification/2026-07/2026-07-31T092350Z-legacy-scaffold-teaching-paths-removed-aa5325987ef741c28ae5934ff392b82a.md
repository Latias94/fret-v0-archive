---
type: "Verification Evidence"
title: "Legacy scaffold teaching paths removed"
description: "Records the verified removal of the 0.1 scaffolds and their default teaching paths."
timestamp: 2026-07-31T09:23:50Z
record_id: "aa5325987ef741c28ae5934ff392b82a"
producer_id: "codex-fret-vnext"
run_id: "scaffold-teaching-cleanup-20260731"
related_plan: "docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md"
git_branch: "refactor/fret-vnext-architecture"
git_commit: "e70daa263c"
---

# Verification

The bounded deletion slice removes both 0.1 scaffold implementations, their embedded templates,
and default documentation or skill paths that could teach the frozen authoring generation.

# Result

- Public and maintainer CLIs reject the removed scaffold commands.
- The `framework-dev` skill profile rejects frozen authoring APIs; retained component sources are
  identified only as migration evidence for their final U14 owners.
- Current public docs state that no supported startup-to-root application path exists before U22.

# Evidence

- `cargo nextest run -p fretboard -p fretboard-dev --all-targets --no-fail-fast`: 107 passed.
- `cargo clippy -p fretboard -p fretboard-dev --all-targets -- -D warnings`: passed.
- Default teaching, recursive skill-anchor, topology, layering, ADR/workstream, CI-wiring, and
  legacy-surface monotonicity gates passed.

# Follow-up

U9 remains open for current-publication dispatch, typed-state deletion, virtual-list callback
removal, placement ownership, and interaction snapshot closure.

# Citations

- Commit `e70daa263c`.
- [Active workstream TODO](../../../../workstreams/fret-vnext-architecture-refactor-v1/TODO.md)
- [Current evidence and gates](../../../../workstreams/fret-vnext-architecture-refactor-v1/EVIDENCE_AND_GATES.md)
- [Authoritative plan](../../../../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md)
