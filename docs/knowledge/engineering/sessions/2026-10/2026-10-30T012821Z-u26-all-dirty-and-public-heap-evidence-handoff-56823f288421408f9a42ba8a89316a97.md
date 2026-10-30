---
type: "Session Handoff"
title: "U26 all-dirty and public heap evidence handoff"
description: "Session Handoff for U26 all-dirty and public heap evidence handoff."
timestamp: 2026-10-30T01:28:21Z
record_id: "56823f288421408f9a42ba8a89316a97"
producer_id: "codex-vnext-integration"
run_id: "u26-all-dirty-dhat-20261030"
source_session: "01a185f4-db4a-7972-b305-6a79531281be"
related_plan: "docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md"
git_branch: "refactor/fret-vnext-architecture"
git_commit: "a46dd08bdc"
---

# Summary

U26 now has a versioned all-dirty source workload and a bounded public-facade Rust heap feasibility
result. The architecture target remains open: no U26 release campaign, ADR 0345 implementation,
U27 product reuse, or U29 decision is implied.

# Verified State

- `ca0efbd367` adds `--scenario all-dirty` to the internal probe. Injected lifecycle coverage
  passes 13 tests and proves root/child scene revisions 0 → 1 → 2 with four captured quads whose
  background paints all change while keyed topology stays fixed.
- One visible diagnostics-on development Metal attempt failed before its first presentation with
  `SurfaceAcquireFailed { source: Other }`; the receipt has zero frames and zero admitted inputs.
  The failed attempt is retained and was not repeated while the console state was unchanged.
- The public DHAT pilot passed 4 warmup plus 64 measured cycles, 128 measured pointer updates,
  64 close/final-exit journeys, and exit code 0. Measurement totals were 69,631,232 allocated
  bytes, net live delta 0, and a nonzero 9,789-byte/122-block final residual. The full profile
  peak includes warmup. Public-ID assertion overhead and DHAT reallocation semantics are retained.
- `a46dd08bdc` archives the pilot source/lock/dirty patch, standard heap profile, structured report,
  release binary, raw logs and independent review with per-entry hashes. Effective RUSTFLAGS and
  Cargo configuration provenance are explicitly unknown.

# Open Threads

- Finish review and execution of the explicit optional `heap-profile` probe feature; keep it out of
  diagnostics-off timing baselines and distinguish process-wide Rust heap counters from owner/live
  sets, native/GPU memory, RSS and copied bytes.
- Complete U26 workload matrix, fixed tuple, actual GPU version 2 execution, diagnostics-off release
  pairs, complete allocation/live-set counters and valid S2/S3/U24a author evidence.
- After U26 admission, implement one versioned code-free publication product and mutation-boundary
  validation for U27, then test equivalent scene assembly/batching in U28/U18a.

# Next Action

The delegated probe slice is limited to `apps/fret-vnext-render-probe` and uses standard DHAT behind
an explicit feature. Review its diff and run focused serial format, nextest, Clippy and feature
commands before any commit.

# Citations

- `docs/workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-10-30_ALL_DIRTY.md`
- `docs/workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-10-30_DHAT_PILOT.md`
- `docs/workstreams/fret-vnext-architecture-refactor-v1/evidence/u26-all-dirty-2026-10-30/README.md`
- `docs/workstreams/fret-vnext-architecture-refactor-v1/evidence/u26-memory-tools-2026-10-30/fret-dhat-pilot-manifest.json`
- `docs/adr/0345-incremental-window-products-and-scene-execution.md`
