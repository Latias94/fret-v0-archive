---
type: "Verification Evidence"
title: "U26 retained-inventory visits and locked-display attempts"
description: "Short-circuit scan observations preserve admission; four source-pinned GPU attempts fail before presentation while the desktop is locked."
timestamp: 2026-10-29T11:27:50Z
record_id: "33c646ad5ea9412e97268201cb50965a"
producer_id: "codex-vnext-integration"
run_id: "session-01a18668-f851-7510-bedc-97e9a022bd50"
source_session: "01a18668-f851-7510-bedc-97e9a022bd50"
related_plan: "docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md"
git_branch: "refactor/fret-vnext-architecture"
git_commit: "8c959cd472"
---

# Verification

Commit `8c959cd472` observes four real retained-product predicate loops through optional borrowed
scalars. Existing ordering, short-circuit rejection and field exhaustiveness remain intact. Only
the existing post-phase pass receives a sample; no duplicate inventory or tree debug mode is used.

# Result

- The complete three-record regression failed before wiring with zero visits instead of three.
  The final proofs cover full scans, a second-record static pointer, early debug-history rejection,
  measured/unmeasured classification equality, and two admitted phases accumulating actual visits.
- The final non-diagnostic owner selection passed 189 tests; six focused diagnostic proofs and
  86 host/probe tests passed. Strict Clippy across the affected all-target chain and repository
  format/layering/topology/workstream/ADR/retained-debt checks passed.
- Five simplification lenses found no issue. Formal review `u26-inventory-visits-ey4r19m7` completed
  with seven Codex results and no findings. No validator launched for the empty merged batch. All
  handles are terminal/closed; no external provider ran.
- Four clean-source Apple M4/Metal attempts failed before first presentation with
  `SurfaceAcquireFailed { source: Other }`. This includes two diagnostics retries and a timing-only
  control. The console reported locked; a two-second display-wake delay did not resolve it.
  Successful actual-GPU export for this source remains unverified.

# Evidence

The immutable raw archive records every failure receipt, source/lock/executable/toolchain/profile
and command. Earlier successful integration archives retain their own source identities. A locked
desktop is a plausible environmental explanation, not an established exclusive cause. No unlock
was attempted and no retry is planned without a display-state change.

# Follow-up

Continue non-display-dependent copy/construction and owner-capacity observations, then complete
the workload and release measurement campaign when the display is available. Do not equate named
predicate visits with all field validation, actual memory loads, physical copy bytes or heap size.
Instrumentation overhead remains unmeasured. U26 and the overall U29 goal remain active; no
architecture verdict follows from the display failure or the known unfinished public facade.

This receiving session remains authoritative after compaction; do not reimport the historical
source session or relaunch the completed review. Source-author S1 remains failed and S2 still
lacks public keyboard ingress.

# Citations

- [Inventory slice](../../../../workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-10-29_INVENTORY_VISITS.md)
- [Failed GPU attempts](../../../../workstreams/fret-vnext-architecture-refactor-v1/evidence/u26-inventory-visits-2026-10-29/README.md)
- [Measurement protocol](../../../../workstreams/fret-vnext-architecture-refactor-v1/evidence/U26_MEASUREMENT_PROTOCOL_V1.md)
- [Current execution](../../../../workstreams/fret-vnext-architecture-refactor-v1/TODO.md)
